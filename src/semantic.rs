//! Semantic codebase search with a zero-dependency on-disk vector cache.
//!
//! Files are chunked by line, embedded through the active provider's
//! OpenAI-compatible `/embeddings` endpoint, and cached under the config
//! directory keyed by canonical workspace path. Incremental updates skip
//! unchanged files (size + mtime). Providers without `/embeddings` fall back
//! to a lexical chunk ranking so the tool still answers offline.

use anyhow::{bail, Context, Result};
use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::api::ChatClient;
use crate::config::Config;

const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_FILES: usize = 2000;
const MAX_INDEX_CHUNKS: usize = 2500;
const CHUNK_LINES: usize = 60;
const CHUNK_OVERLAP: usize = 5;
const CHUNK_MAX_BYTES: usize = 2400;
const EMBED_BATCH: usize = 64;
const SNIPPET_LINES: usize = 3;
const SNIPPET_CHARS: usize = 260;
const CACHE_MAGIC: &[u8; 8] = b"LCVEC01\0";

#[derive(Debug, Clone)]
struct ChunkMeta {
    start_line: u32,
    end_line: u32,
    text: String,
}

#[derive(Debug, Clone)]
struct CachedChunk {
    start_line: u32,
    end_line: u32,
    vector: Vec<f32>,
}

#[derive(Debug, Clone)]
struct CachedFile {
    rel: String,
    size: u64,
    mtime: u64,
    chunks: Vec<CachedChunk>,
}

#[derive(Debug, Clone, Default)]
struct VectorIndex {
    model: String,
    files: Vec<CachedFile>,
}

#[derive(Debug)]
struct SourceFile {
    full: PathBuf,
    rel: String,
    size: u64,
    mtime: u64,
}

fn embedding_model() -> String {
    std::env::var("LAUDACODE_EMBED_MODEL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "text-embedding-3-small".to_string())
}

/// Extensions worth indexing for code/config/doc recall. Hidden files and
/// junk directories are already filtered by `walk_files`.
fn is_indexable(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "rs" | "py"
            | "pyi"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "ts"
            | "tsx"
            | "mts"
            | "cts"
            | "go"
            | "java"
            | "kt"
            | "kts"
            | "c"
            | "h"
            | "cc"
            | "cpp"
            | "cxx"
            | "hpp"
            | "hh"
            | "hxx"
            | "cs"
            | "rb"
            | "php"
            | "swift"
            | "scala"
            | "sh"
            | "bash"
            | "zsh"
            | "lua"
            | "dart"
            | "ex"
            | "exs"
            | "hs"
            | "zig"
            | "pl"
            | "pm"
            | "m"
            | "mm"
            | "r"
            | "vue"
            | "svelte"
            | "html"
            | "htm"
            | "css"
            | "scss"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
            | "md"
            | "txt"
            | "rst"
            | "sql"
            | "xml"
            | "proto"
            | "gradle"
    )
}

fn mtime_nanos(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs().saturating_mul(1_000_000_000) + d.subsec_nanos() as u64)
        .unwrap_or(0)
}

fn source_files(
    cwd: &Path,
    file_filter: Option<&dyn Fn(&Path) -> bool>,
) -> Vec<SourceFile> {
    let mut files = Vec::new();
    crate::tools::walk_files(cwd, &mut |p| {
        if files.len() >= MAX_FILES {
            return false;
        }
        if !is_indexable(p) || file_filter.is_some_and(|allow| !allow(p)) {
            return true;
        }
        let Ok(meta) = std::fs::metadata(p) else {
            return true;
        };
        if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
            return true;
        }
        let rel = p
            .strip_prefix(cwd)
            .unwrap_or(p)
            .to_string_lossy()
            .replace('\\', "/");
        files.push(SourceFile {
            full: p.to_path_buf(),
            rel,
            size: meta.len(),
            mtime: mtime_nanos(&meta),
        });
        true
    });
    files.sort_by(|a, b| a.rel.cmp(&b.rel));
    files
}

fn chunk_text(text: &str) -> Vec<ChunkMeta> {
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return Vec::new();
    }
    let mut chunks = Vec::new();
    let mut start = 0usize;
    while start < lines.len() {
        let mut end = start;
        let mut bytes = 0usize;
        while end < lines.len() && end - start < CHUNK_LINES {
            let next = bytes + lines[end].len() + 1;
            if end > start && next > CHUNK_MAX_BYTES {
                break;
            }
            bytes = next;
            end += 1;
        }
        if end == start {
            end = start + 1;
        }
        let mut body = lines[start..end].join("\n");
        if body.len() > CHUNK_MAX_BYTES {
            let mut cut = CHUNK_MAX_BYTES;
            while cut > 0 && !body.is_char_boundary(cut) {
                cut -= 1;
            }
            body.truncate(cut);
        }
        chunks.push(ChunkMeta {
            start_line: (start + 1) as u32,
            end_line: end as u32,
            text: body,
        });
        if end >= lines.len() {
            break;
        }
        start = (end.saturating_sub(CHUNK_OVERLAP)).max(start + 1);
    }
    chunks
}

fn read_text(path: &Path) -> Option<String> {
    let raw = std::fs::read(path).ok()?;
    if raw.len() as u64 > MAX_FILE_BYTES || raw.contains(&0u8) {
        return None;
    }
    Some(String::from_utf8_lossy(&raw).into_owned())
}

fn fnv_path_hash(cwd: &Path) -> String {
    let real = std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in real.to_string_lossy().as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn cache_file(cwd: &Path) -> PathBuf {
    Config::dir()
        .join("semantic")
        .join(format!("{}.idx", fnv_path_hash(cwd)))
}

fn write_str<W: Write>(w: &mut W, s: &str) -> Result<()> {
    w.write_all(&(s.len() as u32).to_le_bytes())?;
    w.write_all(s.as_bytes())?;
    Ok(())
}

fn write_u32<W: Write>(w: &mut W, v: u32) -> Result<()> {
    w.write_all(&v.to_le_bytes())?;
    Ok(())
}

fn save_index(path: &Path, index: &VectorIndex) -> Result<()> {
    let mut out = Vec::new();
    out.write_all(CACHE_MAGIC)?;
    write_str(&mut out, &index.model)?;
    write_u32(&mut out, index.files.len() as u32)?;
    for file in &index.files {
        write_str(&mut out, &file.rel)?;
        out.write_all(&file.size.to_le_bytes())?;
        out.write_all(&file.mtime.to_le_bytes())?;
        write_u32(&mut out, file.chunks.len() as u32)?;
        for chunk in &file.chunks {
            write_u32(&mut out, chunk.start_line)?;
            write_u32(&mut out, chunk.end_line)?;
            write_u32(&mut out, chunk.vector.len() as u32)?;
            for v in &chunk.vector {
                out.write_all(&v.to_le_bytes())?;
            }
        }
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Unique temp name + rename keeps concurrent sub-agents from seeing a
    // partially written cache. Last writer wins; both contain valid indexes.
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("idx.tmp.{}.{seq}", std::process::id()));
    let write_res = std::fs::write(&tmp, &out).and_then(|()| std::fs::rename(&tmp, path));
    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    write_res?;
    Ok(())
}

fn read_str<R: Read>(r: &mut R) -> Result<String> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    anyhow::ensure!(len <= 64 * 1024, "corrupt semantic cache string length");
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)?;
    String::from_utf8(buf).context("corrupt semantic cache string")
}

fn read_u32<R: Read>(r: &mut R) -> Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_u64<R: Read>(r: &mut R) -> Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}

fn load_index(path: &Path) -> Result<VectorIndex> {
    let raw = std::fs::read(path)?;
    let mut cur = Cursor::new(raw);
    let mut magic = [0u8; 8];
    cur.read_exact(&mut magic)?;
    anyhow::ensure!(&magic == CACHE_MAGIC, "semantic cache magic mismatch");
    let model = read_str(&mut cur)?;
    let file_count = read_u32(&mut cur)? as usize;
    anyhow::ensure!(file_count <= MAX_FILES, "semantic cache file count invalid");
    let mut files = Vec::with_capacity(file_count);
    for _ in 0..file_count {
        let rel = read_str(&mut cur)?;
        let size = read_u64(&mut cur)?;
        let mtime = read_u64(&mut cur)?;
        let chunk_count = read_u32(&mut cur)? as usize;
        anyhow::ensure!(
            chunk_count <= MAX_INDEX_CHUNKS,
            "semantic cache chunk count invalid"
        );
        let mut chunks = Vec::with_capacity(chunk_count);
        for _ in 0..chunk_count {
            let start_line = read_u32(&mut cur)?;
            let end_line = read_u32(&mut cur)?;
            let dims = read_u32(&mut cur)? as usize;
            anyhow::ensure!(dims <= 8192, "semantic cache vector dimension invalid");
            let mut vector = Vec::with_capacity(dims);
            for _ in 0..dims {
                let mut b = [0u8; 4];
                cur.read_exact(&mut b)?;
                vector.push(f32::from_le_bytes(b));
            }
            chunks.push(CachedChunk {
                start_line,
                end_line,
                vector,
            });
        }
        files.push(CachedFile {
            rel,
            size,
            mtime,
            chunks,
        });
    }
    Ok(VectorIndex { model, files })
}

/// Refresh the vector cache incrementally and return the index ready to query.
fn is_cancelled(cancel: Option<&std::sync::atomic::AtomicBool>) -> bool {
    cancel.is_some_and(|c| c.load(Ordering::Relaxed))
}

async fn build_index(
    client: &ChatClient,
    model: &str,
    cwd: &Path,
    cache_path: &Path,
    file_filter: Option<&dyn Fn(&Path) -> bool>,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<VectorIndex> {
    if is_cancelled(cancel) {
        bail!("interrupted by user");
    }
    let sources = source_files(cwd, file_filter);
    if sources.is_empty() {
        let index = VectorIndex {
            model: model.to_string(),
            files: Vec::new(),
        };
        return Ok(index);
    }
    let mut old: HashMap<String, CachedFile> = HashMap::new();
    if let Ok(loaded) = load_index(cache_path) {
        if loaded.model == model {
            for f in loaded.files {
                old.insert(f.rel.clone(), f);
            }
        }
    }

    struct PendingFile {
        rel: String,
        size: u64,
        mtime: u64,
        chunks: Vec<ChunkMeta>,
    }

    let mut files: Vec<CachedFile> = Vec::new();
    let mut pending: Vec<PendingFile> = Vec::new();
    let mut chunk_budget = MAX_INDEX_CHUNKS;
    for src in sources {
        if chunk_budget == 0 {
            break;
        }
        if let Some(cached) = old.remove(&src.rel) {
            if cached.size == src.size && cached.mtime == src.mtime && !cached.chunks.is_empty() {
                let take = cached.chunks.len().min(chunk_budget);
                chunk_budget -= take;
                let mut chunks = cached.chunks;
                chunks.truncate(take);
                files.push(CachedFile {
                    rel: src.rel,
                    size: src.size,
                    mtime: src.mtime,
                    chunks,
                });
                continue;
            }
        }
        let Some(text) = read_text(&src.full) else {
            continue;
        };
        let all_chunks = chunk_text(&text);
        if all_chunks.is_empty() {
            continue;
        }
        let take = all_chunks.len().min(chunk_budget);
        chunk_budget -= take;
        let mut chunks = all_chunks;
        chunks.truncate(take);
        pending.push(PendingFile {
            rel: src.rel,
            size: src.size,
            mtime: src.mtime,
            chunks,
        });
    }

    // Embed pending chunks in batches so one request cannot grow unbounded.
    // Inputs are flattened file-by-file, chunk-by-chunk; the returned vectors
    // stay in that order, so zipping them back below is deterministic.
    let flat_inputs: Vec<String> = pending
        .iter()
        .flat_map(|pf| pf.chunks.iter().map(|ch| ch.text.clone()))
        .collect();
    let mut all_vectors: Vec<Vec<f32>> = Vec::with_capacity(flat_inputs.len());
    let mut cursor = 0usize;
    while cursor < flat_inputs.len() {
        if is_cancelled(cancel) {
            bail!("interrupted by user");
        }
        let end = (cursor + EMBED_BATCH).min(flat_inputs.len());
        let vectors = client.embed(model, &flat_inputs[cursor..end]).await?;
        anyhow::ensure!(
            vectors.len() == end - cursor,
            "embedding count mismatch"
        );
        all_vectors.extend(vectors);
        cursor = end;
    }
    let mut vectors = all_vectors.into_iter();
    for pf in pending {
        let mut chunks = Vec::with_capacity(pf.chunks.len());
        for meta in pf.chunks {
            let vector = vectors
                .next()
                .context("embedding stream ended before chunk")?;
            chunks.push(CachedChunk {
                start_line: meta.start_line,
                end_line: meta.end_line,
                vector,
            });
        }
        files.push(CachedFile {
            rel: pf.rel,
            size: pf.size,
            mtime: pf.mtime,
            chunks,
        });
    }
    files.sort_by(|a, b| a.rel.cmp(&b.rel));
    let index = VectorIndex {
        model: model.to_string(),
        files,
    };
    let _ = save_index(cache_path, &index);
    Ok(index)
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let (mut dot, mut na, mut nb) = (0f64, 0f64, 0f64);
    for (x, y) in a.iter().zip(b) {
        let (x, y) = (f64::from(*x), f64::from(*y));
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 {
        return 0.0;
    }
    (dot / (na.sqrt() * nb.sqrt())) as f32
}

fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() || ch == '_' {
            cur.push(ch.to_ascii_lowercase());
        } else if !cur.is_empty() {
            if cur.len() >= 2 {
                out.push(std::mem::take(&mut cur));
            } else {
                cur.clear();
            }
        }
    }
    if cur.len() >= 2 {
        out.push(cur);
    }
    out
}

fn snippet_from_text(text: &str) -> String {
    let mut parts = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        parts.push(line);
        if parts.len() >= SNIPPET_LINES {
            break;
        }
    }
    let mut joined = parts.join(" ⏎ ");
    if joined.chars().count() > SNIPPET_CHARS {
        joined = joined.chars().take(SNIPPET_CHARS).collect::<String>() + "…";
    }
    joined
}

fn snippet_from_file(cwd: &Path, rel: &str, start: u32, end: u32) -> String {
    let Some(text) = read_text(&cwd.join(rel)) else {
        return String::new();
    };
    let selected: String = text
        .lines()
        .skip(start.saturating_sub(1) as usize)
        .take((end.saturating_sub(start) + 1) as usize)
        .collect::<Vec<_>>()
        .join("\n");
    snippet_from_text(&selected)
}

fn format_hits(query: &str, hits: &[String], top_k: usize) -> String {
    if hits.is_empty() {
        return format!("no semantic matches for '{query}' (top_k={top_k})");
    }
    let mut out = format!("[semantic_search: {query}]\n");
    for (i, h) in hits.iter().enumerate() {
        out.push_str(&format!("{}. {h}\n", i + 1));
    }
    out.trim_end().to_string()
}

fn lexical_search(
    cwd: &Path,
    query: &str,
    top_k: usize,
    file_filter: Option<&dyn Fn(&Path) -> bool>,
) -> Result<String> {
    let query_words = tokens(query);
    let q_lower = query.trim().to_lowercase();
    let sources = source_files(cwd, file_filter);
    let mut scored: Vec<(f32, String, u32, String)> = Vec::new();
    for src in sources {
        let Some(text) = read_text(&src.full) else {
            continue;
        };
        for chunk in chunk_text(&text) {
            let lower = chunk.text.to_lowercase();
            let mut score = 0f32;
            let mut covered = 0usize;
            for word in &query_words {
                let n = lower.matches(word.as_str()).count();
                if n > 0 {
                    covered += 1;
                    score += (n.min(5) as f32) * (word.len().max(2) as f32).sqrt();
                }
            }
            if !q_lower.is_empty() && lower.contains(&q_lower) {
                score += 8.0;
            }
            if score == 0.0 {
                continue;
            }
            if !query_words.is_empty() {
                score *= 0.5 + 0.5 * (covered as f32 / query_words.len() as f32);
            }
            let snippet = snippet_from_text(&chunk.text);
            let hit = format!(
                "{}:{}-{}  {}",
                src.rel, chunk.start_line, chunk.end_line, snippet
            );
            scored.push((score, src.rel.clone(), chunk.start_line, hit));
        }
    }
    scored.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    let hits: Vec<String> = scored
        .into_iter()
        .take(top_k)
        .map(|(_, _, _, h)| h)
        .collect();
    Ok(format_hits(query, &hits, top_k))
}

/// Search the workspace conceptually. Tries vector embeddings + cached index
/// first; on any embedding/endpoint failure falls back to lexical chunk
/// ranking with a visible notice rather than failing the tool call.
pub async fn search(
    client: &ChatClient,
    cwd: &Path,
    query: &str,
    top_k: usize,
    file_filter: Option<&dyn Fn(&Path) -> bool>,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<String> {
    let query = query.trim();
    if query.is_empty() {
        bail!("query must not be empty");
    }
    let top_k = top_k.clamp(1, 20);
    let model = embedding_model();
    let cache = cache_file(cwd);

    let vector_result: Result<String> = async {
        let index = build_index(client, &model, cwd, &cache, file_filter, cancel).await?;
        if is_cancelled(cancel) {
            bail!("interrupted by user");
        }
        if index.files.is_empty() {
            return Ok(format!(
                "no indexable files in {} (semantic index empty)",
                cwd.display()
            ));
        }
        anyhow::ensure!(index.model == model, "semantic cache model mismatch");
        let qvec = client
            .embed(&model, &[query.to_string()])
            .await
            .context("embedding query")?
            .into_iter()
            .next()
            .context("embedding query returned no vector")?;
        let words: HashSet<String> = tokens(query).into_iter().collect();
        let mut scored: Vec<(f32, String, u32, u32)> = Vec::new();
        for file in &index.files {
            if file_filter.is_some_and(|allow| !allow(&cwd.join(&file.rel))) {
                continue;
            }
            for chunk in &file.chunks {
                let score = cosine(&qvec, &chunk.vector);
                if score.is_finite() {
                    scored.push((score, file.rel.clone(), chunk.start_line, chunk.end_line));
                }
            }
        }
        scored.sort_by(|a, b| {
            b.0.partial_cmp(&a.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        let mut hits = Vec::new();
        for (score, rel, start, end) in scored.into_iter().take(top_k) {
            if is_cancelled(cancel) {
                bail!("interrupted by user");
            }
            let mut snippet = snippet_from_file(cwd, &rel, start, end);
            if let Some(text) = read_text(&cwd.join(&rel)) {
                if let Some(line) = text
                    .lines()
                    .skip(start.saturating_sub(1) as usize)
                    .take((end.saturating_sub(start) + 1) as usize)
                    .find(|l| {
                        let low = l.to_lowercase();
                        words.iter().any(|w| low.contains(w.as_str()))
                    })
                {
                    let line = line.trim();
                    if !line.is_empty() {
                        snippet = line.chars().take(SNIPPET_CHARS).collect();
                    }
                }
            }
            hits.push(format!(
                "{rel}:{start}-{end}  (score {score:.3})  {snippet}"
            ));
        }
        Ok(format_hits(query, &hits, top_k))
    }
    .await;

    if is_cancelled(cancel) {
        bail!("interrupted by user");
    }
    match vector_result {
        Ok(out) => Ok(out),
        Err(e) => {
            if is_cancelled(cancel) {
                return Err(e);
            }
            let reason: String = format!("{e:#}")
                .lines()
                .next()
                .unwrap_or("unavailable")
                .chars()
                .take(180)
                .collect();
            let lexical = lexical_search(cwd, query, top_k, file_filter)?;
            Ok(format!(
                "[semantic] embeddings unavailable ({reason}); fell back to lexical ranking.\n{lexical}"
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunking_keeps_line_ranges_and_overlaps_tail() {
        let text = (1..=130)
            .map(|i| format!("line {i} content"))
            .collect::<Vec<_>>()
            .join("\n");
        let chunks = chunk_text(&text);
        assert!(chunks.len() >= 3, "expected multiple chunks: {}", chunks.len());
        assert_eq!(chunks[0].start_line, 1);
        assert_eq!(chunks[0].end_line, 60);
        assert_eq!(chunks[1].start_line, 56);
        assert_eq!(chunks.last().unwrap().end_line, 130);
        assert!(chunks.iter().all(|c| c.start_line >= 1 && c.end_line >= c.start_line));
    }

    #[test]
    fn index_serialization_roundtrips() {
        let dir = std::env::temp_dir().join(format!("lc-svec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.idx");
        let index = VectorIndex {
            model: "embed-test".into(),
            files: vec![CachedFile {
                rel: "src/a.rs".into(),
                size: 42,
                mtime: 123456789,
                chunks: vec![CachedChunk {
                    start_line: 1,
                    end_line: 10,
                    vector: vec![0.25, -0.5, 1.0],
                }],
            }],
        };
        save_index(&path, &index).unwrap();
        let loaded = load_index(&path).unwrap();
        assert_eq!(loaded.model, "embed-test");
        assert_eq!(loaded.files.len(), 1);
        assert_eq!(loaded.files[0].rel, "src/a.rs");
        assert_eq!(loaded.files[0].chunks[0].vector, vec![0.25, -0.5, 1.0]);

        let bad = dir.join("bad.idx");
        std::fs::write(&bad, b"not a cache").unwrap();
        assert!(load_index(&bad).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn lexical_fallback_ranks_matching_chunks() {
        let dir = std::env::temp_dir().join(format!("lc-slex-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("src/auth.rs"),
            "fn authenticate(token: &str) -> bool {\n    // handle expired token\n    token.len() > 3\n}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("src/render.rs"),
            "fn render_button() {\n    println!(\"hello\");\n}\n",
        )
        .unwrap();
        let out = lexical_search(&dir, "token authorization expired", 3, None).unwrap();
        assert!(out.contains("src/auth.rs"), "{out}");
        assert!(!out.contains("src/render.rs"), "{out}");
        assert!(out.contains("token"), "{out}");

        let denied = lexical_search(&dir, "token", 3, Some(&|_| false)).unwrap();
        assert!(denied.contains("no semantic matches"), "{denied}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn cosine_is_scale_invariant_and_handles_mismatch() {
        assert!((cosine(&[1.0, 0.0], &[2.0, 0.0]) - 1.0).abs() < 1e-6);
        assert!(cosine(&[1.0, 0.0], &[0.0, 1.0]).abs() < 1e-6);
        assert_eq!(cosine(&[1.0], &[1.0, 2.0]), 0.0);
        assert_eq!(cosine(&[0.0, 0.0], &[1.0, 0.0]), 0.0);
    }

    #[test]
    fn cache_path_is_stable_and_workspace_specific() {
        let cwd = std::env::current_dir().unwrap();
        let a = fnv_path_hash(&cwd);
        let b = fnv_path_hash(&cwd);
        assert_eq!(a, b);
        assert_eq!(a.len(), 16);
        assert!(cache_file(&cwd).to_string_lossy().contains("semantic"));
    }
}
