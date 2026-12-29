//! Zero-config symbol search, AST outlines and declaration queries.
//!
//! Supported languages are parsed with tree-sitter grammars (Rust, Python,
//! JS/TS, Go, C/C++, Java, HTML/CSS, JSON, TOML, YAML). Other source files
//! fall back to the original line heuristics for `find_symbol`; outline and
//! ast_query are AST-only and report unsupported extensions.

use anyhow::{bail, Result};
use regex::Regex;
use std::path::Path;
use std::sync::OnceLock;

const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_HITS: usize = 60;
const MAX_LINE_CHARS: usize = 200;
const MAX_OUTLINE_SYMBOLS: usize = 200;

fn compiled<'a>(cell: &'a OnceLock<Regex>, pat: &str) -> &'a Regex {
    cell.get_or_init(|| Regex::new(pat).expect("valid symbol regex"))
}

fn is_source_ext(ext: &str) -> bool {
    matches!(
        ext,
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
            | "json"
            | "toml"
            | "yaml"
            | "yml"
    )
}

fn is_source_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| is_source_ext(&e.to_ascii_lowercase()))
}

/// Extract the declared symbol name from one source line, if any.
fn symbol_name(line: &str) -> Option<&str> {
    let t = line.trim();
    if t.is_empty()
        || t.starts_with("//")
        || t.starts_with('#')
        || t.starts_with("/*")
        || t.starts_with('*')
        || t.starts_with("--")
        || t.starts_with(';')
    {
        return None;
    }
    static DEF: OnceLock<Regex> = OnceLock::new();
    static TY: OnceLock<Regex> = OnceLock::new();
    static SHELL: OnceLock<Regex> = OnceLock::new();
    static LUA_VAR: OnceLock<Regex> = OnceLock::new();
    static METHOD: OnceLock<Regex> = OnceLock::new();
    static HS_SIG: OnceLock<Regex> = OnceLock::new();

    let def = compiled(
        &DEF,
        r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:export\s+)?(?:default\s+)?(?:async\s+)?(?:unsafe\s+)?(?:static\s+)?(?:inline\s+)?(?:public\s+|private\s+|protected\s+|internal\s+|open\s+|override\s+|suspend\s+|abstract\s+|final\s+)*(?:fn|func|fun|defp?|defmodule|function|sub|proc)\s+(?:\([^)]*\)\s+)?([A-Za-z_$][\w$]*)",
    );
    if let Some(c) = def.captures(t) {
        let name = c.get(1).map(|m| m.as_str()).unwrap_or("");
        if name != "self" && !name.is_empty() {
            return Some(name);
        }
    }
    let ty = compiled(
        &TY,
        r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:export\s+)?(?:default\s+)?(?:public\s+|private\s+|protected\s+|internal\s+|abstract\s+|final\s+|sealed\s+|open\s+|data\s+)*(?:class|struct|enum|trait|interface|type|union|protocol|module|namespace|record|object|newtype)\s+([A-Za-z_$][\w$]*)",
    );
    if let Some(c) = ty.captures(t) {
        return c.get(1).map(|m| m.as_str());
    }
    let shell = compiled(&SHELL, r"^\s*(?:function\s+)?([A-Za-z_][\w-]*)\s*\(\)\s*\{");
    if let Some(c) = shell.captures(t) {
        return c.get(1).map(|m| m.as_str()).filter(|n| *n != "function");
    }
    let lua_var = compiled(
        &LUA_VAR,
        r"^\s*(?:local\s+)?([A-Za-z_]\w*)\s*=\s*function\b",
    );
    if let Some(c) = lua_var.captures(t) {
        return c.get(1).map(|m| m.as_str());
    }
    let method = compiled(
        &METHOD,
        r"^\s*(?:[A-Za-z_][\w:<>,\[\]&*?]*\s+)+([A-Za-z_~][\w]*)\s*\([^;{}]*\)\s*[^{};=]*\{\s*$",
    );
    if let Some(c) = method.captures(t) {
        let name = c.get(1).map(|m| m.as_str()).unwrap_or("");
        if !is_control(name) {
            return Some(name);
        }
    }
    // JS/TS bare class method: `foo(a) {`
    static BARE_METHOD: OnceLock<Regex> = OnceLock::new();
    let bare = compiled(
        &BARE_METHOD,
        r"^\s*([A-Za-z_$][\w$]*)\s*\([^;{}]*\)\s*\{\s*$",
    );
    if let Some(c) = bare.captures(t) {
        let name = c.get(1).map(|m| m.as_str()).unwrap_or("");
        if !is_control(name) {
            return Some(name);
        }
    }
    let hs = compiled(&HS_SIG, r"^([a-z_]\w*)\s*::");
    if let Some(c) = hs.captures(t) {
        return c.get(1).map(|m| m.as_str());
    }
    None
}

fn is_control(name: &str) -> bool {
    matches!(
        name,
        "if" | "for"
            | "while"
            | "switch"
            | "catch"
            | "return"
            | "else"
            | "do"
            | "function"
            | "class"
            | "struct"
            | "new"
            | "throw"
            | "using"
            | "lock"
            | "match"
            | "with"
            | "yield"
            | "await"
            | "elseif"
            | "unless"
            | "until"
            | "when"
    )
}

fn clip(s: &str) -> String {
    if s.chars().count() <= MAX_LINE_CHARS {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(MAX_LINE_CHARS).collect();
        t.push('…');
        t
    }
}

// ---------------------------------------------------------------------------
// Tree-sitter AST extraction
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lang {
    Rust,
    Python,
    JavaScript,
    TypeScript,
    Tsx,
    Go,
    C,
    Cpp,
    Java,
    Html,
    Css,
    Json,
    Toml,
    Yaml,
}

impl Lang {
    fn label(self) -> &'static str {
        match self {
            Lang::Rust => "rust",
            Lang::Python => "python",
            Lang::JavaScript => "javascript",
            Lang::TypeScript => "typescript",
            Lang::Tsx => "tsx",
            Lang::Go => "go",
            Lang::C => "c",
            Lang::Cpp => "cpp",
            Lang::Java => "java",
            Lang::Html => "html",
            Lang::Css => "css",
            Lang::Json => "json",
            Lang::Toml => "toml",
            Lang::Yaml => "yaml",
        }
    }

    fn from_ext(ext: &str) -> Option<Self> {
        Some(match ext {
            "rs" => Lang::Rust,
            "py" | "pyi" => Lang::Python,
            "js" | "jsx" | "mjs" | "cjs" => Lang::JavaScript,
            "ts" | "mts" | "cts" => Lang::TypeScript,
            "tsx" => Lang::Tsx,
            "go" => Lang::Go,
            "c" | "h" => Lang::C,
            "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => Lang::Cpp,
            "java" => Lang::Java,
            "html" | "htm" => Lang::Html,
            "css" => Lang::Css,
            "json" => Lang::Json,
            "toml" => Lang::Toml,
            "yaml" | "yml" => Lang::Yaml,
            _ => return None,
        })
    }

    fn grammar(self) -> tree_sitter::Language {
        match self {
            Lang::Rust => tree_sitter_rust::LANGUAGE.into(),
            Lang::Python => tree_sitter_python::LANGUAGE.into(),
            Lang::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Lang::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Lang::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Lang::Go => tree_sitter_go::LANGUAGE.into(),
            Lang::C => tree_sitter_c::LANGUAGE.into(),
            Lang::Cpp => tree_sitter_cpp::LANGUAGE.into(),
            Lang::Java => tree_sitter_java::LANGUAGE.into(),
            Lang::Html => tree_sitter_html::LANGUAGE.into(),
            Lang::Css => tree_sitter_css::LANGUAGE.into(),
            Lang::Json => tree_sitter_json::LANGUAGE.into(),
            Lang::Toml => tree_sitter_toml_ng::LANGUAGE.into(),
            Lang::Yaml => tree_sitter_yaml::LANGUAGE.into(),
        }
    }
}

#[derive(Debug, Clone)]
struct Symbol {
    kind: &'static str,
    name: String,
    /// 1-based inclusive line range.
    line: usize,
    end_line: usize,
    /// Nesting among extracted symbols: top-level is 0.
    depth: usize,
    doc: Option<String>,
}

fn node_text(node: tree_sitter::Node, src: &str) -> Option<String> {
    node.utf8_text(src.as_bytes())
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn field_text(node: tree_sitter::Node, field: &str, src: &str) -> Option<String> {
    node.child_by_field_name(field)
        .and_then(|n| node_text(n, src))
}

fn namespace(name: String) -> String {
    name.chars().filter(|c| *c != '\n' && *c != '\r').collect()
}

/// Recursively find the first identifier-ish text inside a declarator.
fn declarator_name(node: tree_sitter::Node, src: &str) -> Option<String> {
    match node.kind() {
        "identifier" | "field_identifier" | "type_identifier" | "operator_name"
        | "destructor_name" | "qualified_identifier" | "template_function" => {
            return node_text(node, src)
        }
        _ => {}
    }
    if let Some(n) = node.child_by_field_name("name") {
        if let Some(t) = node_text(n, src) {
            return Some(t);
        }
    }
    if let Some(decl) = node.child_by_field_name("declarator") {
        if let Some(t) = declarator_name(decl, src) {
            return Some(t);
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if matches!(
            child.kind(),
            "parameter_list" | "type_parameter_list" | "template_argument_list"
        ) {
            continue;
        }
        if let Some(t) = declarator_name(child, src) {
            return Some(t);
        }
    }
    None
}

fn tag_of_element(node: tree_sitter::Node, src: &str) -> Option<String> {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if matches!(child.kind(), "start_tag" | "self_closing_tag") {
            let mut c2 = child.walk();
            for part in child.named_children(&mut c2) {
                if part.kind() == "tag_name" {
                    let mut name = node_text(part, src)?;
                    // Add #id when present so repeated elements stay distinguishable.
                    let mut a = child.walk();
                    for attr in child.named_children(&mut a) {
                        if attr.kind() == "attribute" {
                            if let Some(k) = attr
                                .named_child(0)
                                .and_then(|n| node_text(n, src))
                            {
                                if k == "id" {
                                    if let Some(v) = attr.named_child(1).and_then(|n| node_text(n, src)) {
                                        let v = v.trim_matches(['"', '\'']).to_string();
                                        if !v.is_empty() {
                                            name.push('#');
                                            name.push_str(&v);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    return Some(name);
                }
            }
        }
    }
    None
}

fn first_line_clipped(node: tree_sitter::Node, src: &str, max: usize) -> String {
    let raw = node_text(node, src).unwrap_or_default();
    let line = raw.lines().next().unwrap_or("").trim();
    let line = line.split('{').next().unwrap_or(line).trim();
    let mut out: String = line.chars().take(max).collect();
    if line.chars().count() > max {
        out.push('…');
    }
    out
}

fn node_symbol(node: tree_sitter::Node, src: &str, lang: Lang) -> Option<(&'static str, String)> {
    let kind = node.kind();
    let named = |field: &str| field_text(node, field, src);
    let result = match lang {
        Lang::Rust => match kind {
            "function_item" | "function_signature_item" => {
                Some(("function", named("name")?))
            }
            "struct_item" => Some(("struct", named("name")?)),
            "enum_item" => Some(("enum", named("name")?)),
            "trait_item" => Some(("trait", named("name")?)),
            "impl_item" => {
                let ty = named("type")?;
                let name = match named("trait") {
                    Some(tr) => format!("impl {tr} for {ty}"),
                    None => format!("impl {ty}"),
                };
                Some(("impl", name))
            }
            "mod_item" => Some(("module", named("name")?)),
            "const_item" => Some(("const", named("name")?)),
            "static_item" => Some(("static", named("name")?)),
            "type_item" => Some(("type", named("name")?)),
            "macro_definition" => Some(("macro", named("name")?)),
            "union_item" => Some(("union", named("name")?)),
            _ => None,
        },
        Lang::Python => match kind {
            "function_definition" => Some(("function", named("name")?)),
            "class_definition" => Some(("class", named("name")?)),
            _ => None,
        },
        Lang::JavaScript | Lang::TypeScript | Lang::Tsx => match kind {
            "function_declaration"
            | "generator_function_declaration"
            | "function_signature" => Some(("function", named("name")?)),
            "class_declaration" | "abstract_class_declaration" => {
                Some(("class", named("name")?))
            }
            "method_definition" | "method_signature" => Some(("method", named("name")?)),
            "interface_declaration" => Some(("interface", named("name")?)),
            "type_alias_declaration" => Some(("type", named("name")?)),
            "enum_declaration" => Some(("enum", named("name")?)),
            "field_definition" => Some(("field", named("property")?)),
            "variable_declarator" => {
                let value = node.child_by_field_name("value")?;
                if matches!(
                    value.kind(),
                    "arrow_function" | "function_expression" | "generator_function"
                ) {
                    Some(("function", named("name")?))
                } else {
                    None
                }
            }
            "lexical_declaration" | "variable_declaration" => {
                // Covered by the variable_declarator child; skip wrapper.
                None
            }
            _ => None,
        },
        Lang::Go => match kind {
            "function_declaration" => Some(("function", named("name")?)),
            "method_declaration" => Some(("method", named("name")?)),
            "type_spec" | "type_alias" => {
                let ty = node.child_by_field_name("type");
                let sym_kind = match ty.map(|t| t.kind()) {
                    Some("struct_type") => "struct",
                    Some("interface_type") => "interface",
                    _ => "type",
                };
                Some((sym_kind, named("name")?))
            }
            _ => None,
        },
        Lang::C | Lang::Cpp => match kind {
            "function_definition" => {
                let decl = node.child_by_field_name("declarator")?;
                Some(("function", declarator_name(decl, src)?))
            }
            "struct_specifier" => Some(("struct", named("name")?)),
            "enum_specifier" => Some(("enum", named("name")?)),
            "union_specifier" => Some(("union", named("name")?)),
            "class_specifier" if lang == Lang::Cpp => Some(("class", named("name")?)),
            "namespace_definition" if lang == Lang::Cpp => {
                Some(("namespace", named("name")?))
            }
            "type_definition" | "alias_declaration" => {
                let decl = node.child_by_field_name("declarator")?;
                Some(("type", declarator_name(decl, src)?))
            }
            "preproc_function_def" => Some(("macro", named("name")?)),
            _ => None,
        },
        Lang::Java => match kind {
            "class_declaration" => Some(("class", named("name")?)),
            "interface_declaration" => Some(("interface", named("name")?)),
            "enum_declaration" => Some(("enum", named("name")?)),
            "record_declaration" => Some(("record", named("name")?)),
            "annotation_type_declaration" => Some(("annotation", named("name")?)),
            "method_declaration" => Some(("method", named("name")?)),
            "constructor_declaration" => Some(("constructor", named("name")?)),
            "field_declaration" => {
                let mut c = node.walk();
                for child in node.named_children(&mut c) {
                    if child.kind() == "variable_declarator" {
                        if let Some(n) = child
                            .child_by_field_name("name")
                            .and_then(|x| node_text(x, src))
                        {
                            return Some(("field", n));
                        }
                    }
                }
                None
            }
            _ => None,
        },
        Lang::Html => match kind {
            "element" => Some(("element", tag_of_element(node, src)?)),
            "script_element" => {
                let first = first_line_clipped(node, src, 80);
                let name = if first.is_empty() { "script".into() } else { first };
                Some(("script", name))
            }
            "style_element" => Some(("style", "style".into())),
            _ => None,
        },
        Lang::Css => match kind {
            "rule_set" => Some(("rule", first_line_clipped(node, src, 100))),
            "media_statement" => Some(("media", first_line_clipped(node, src, 100))),
            "keyframes_statement" => Some(("keyframes", first_line_clipped(node, src, 100))),
            "at_rule" => Some(("at-rule", first_line_clipped(node, src, 100))),
            _ => None,
        },
        Lang::Json => match kind {
            "pair" => {
                let key = named("key")?;
                Some(("key", key.trim_matches('"').to_string()))
            }
            _ => None,
        },
        Lang::Toml => match kind {
            "table" | "table_array_element" => {
                let key = first_line_clipped(node, src, 100);
                Some(("table", key.trim_matches(['[', ']']).trim().to_string()))
            }
            "pair" => {
                let key = node
                    .named_child(0)
                    .and_then(|n| node_text(n, src))?;
                Some(("key", key))
            }
            _ => None,
        },
        Lang::Yaml => match kind {
            "block_mapping_pair" | "flow_pair" => {
                let key = node
                    .child_by_field_name("key")
                    .and_then(|n| node_text(n, src))
                    .or_else(|| node.named_child(0).and_then(|n| node_text(n, src)))?;
                Some(("key", key.trim_end_matches(':').trim().to_string()))
            }
            _ => None,
        },
    };
    result.map(|(k, n)| (k, namespace(n)))
}

fn line_comment_text(raw: &str) -> String {
    let mut out = String::new();
    for line in raw.lines() {
        let mut t = line.trim();
        for prefix in ["///", "//!", "//", "/**", "/*", "*", "--"] {
            if let Some(rest) = t.strip_prefix(prefix) {
                t = rest;
                break;
            }
        }
        if let Some(rest) = t.strip_suffix("*/") {
            t = rest;
        }
        let t = t.trim();
        if !t.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(t);
        }
    }
    let mut clipped: String = out.chars().take(200).collect();
    if out.chars().count() > 200 {
        clipped.push('…');
    }
    clipped
}

fn doc_for(node: tree_sitter::Node, src: &str, lang: Lang) -> Option<String> {
    // Python docstrings live in the body as a leading string expression.
    if lang == Lang::Python {
        let body = node.child_by_field_name("body")?;
        let first = body.named_child(0)?;
        if first.kind() == "expression_statement" {
            let mut c = first.walk();
            let string_node = first
                .named_children(&mut c)
                .find(|n| matches!(n.kind(), "string" | "string_content"));
            if let Some(s) = string_node {
                if let Some(t) = node_text(s, src) {
                    let t = t
                        .trim_start_matches(['r', 'u', 'b', 'f', 'R', 'U', 'B', 'F'])
                        .trim_matches(['"', '\''])
                        .trim();
                    if !t.is_empty() {
                        let mut out: String = t.chars().take(200).collect();
                        if t.chars().count() > 200 {
                            out.push('…');
                        }
                        return Some(out);
                    }
                }
            }
        }
    }
    // C-style/JS/Rust comments immediately preceding the declaration.
    let mut parts: Vec<String> = Vec::new();
    let mut expected_row = node.start_position().row;
    let mut cur = node.prev_named_sibling();
    while let Some(p) = cur {
        let kind = p.kind();
        let comment = matches!(
            kind,
            "line_comment" | "block_comment" | "comment" | "doc_comment"
        );
        if !comment || p.end_position().row + 1 < expected_row {
            break;
        }
        let text = p
            .utf8_text(src.as_bytes())
            .ok()
            .map(line_comment_text)
            .unwrap_or_default();
        if !text.is_empty() {
            parts.push(text);
        }
        expected_row = p.start_position().row;
        cur = p.prev_named_sibling();
    }
    if parts.is_empty() {
        return None;
    }
    parts.reverse();
    let joined = parts.join(" ");
    let mut out: String = joined.chars().take(200).collect();
    if joined.chars().count() > 200 {
        out.push('…');
    }
    Some(out)
}

fn collect_symbols(
    node: tree_sitter::Node,
    src: &str,
    lang: Lang,
    depth: usize,
    out: &mut Vec<Symbol>,
    truncated: &mut bool,
) {
    if out.len() >= MAX_OUTLINE_SYMBOLS {
        *truncated = true;
        return;
    }
    if depth > 64 {
        *truncated = true;
        return;
    }
    let mut child_depth = depth;
    if let Some((kind, name)) = node_symbol(node, src, lang) {
        out.push(Symbol {
            kind,
            name,
            line: node.start_position().row + 1,
            end_line: node.end_position().row + 1,
            depth,
            doc: doc_for(node, src, lang),
        });
        child_depth = depth + 1;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if out.len() >= MAX_OUTLINE_SYMBOLS {
            *truncated = true;
            break;
        }
        collect_symbols(child, src, lang, child_depth, out, truncated);
    }
}

fn parse_symbols(ext: &str, src: &str) -> Option<(Lang, Vec<Symbol>, bool)> {
    let lang = Lang::from_ext(ext)?;
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&lang.grammar()).is_err() {
        return None;
    }
    let tree = parser.parse(src, None)?;
    let mut out = Vec::new();
    let mut truncated = false;
    collect_symbols(tree.root_node(), src, lang, 0, &mut out, &mut truncated);
    Some((lang, out, truncated))
}

fn read_source(path: &Path) -> Result<String> {
    let meta = std::fs::metadata(path)?;
    if !meta.is_file() {
        bail!("not a file: {}", path.display());
    }
    if meta.len() > MAX_FILE_BYTES {
        bail!(
            "file too large to parse ({} bytes, limit {MAX_FILE_BYTES})",
            meta.len()
        );
    }
    let raw = std::fs::read(path)?;
    if raw.contains(&0u8) {
        bail!("binary file: {}", path.display());
    }
    Ok(String::from_utf8_lossy(&raw).into_owned())
}

fn ext_of(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Token-efficient AST outline for one file: indented `kind name (Lx-y)`
/// lines with a short leading doc comment/docstring when present.
pub fn outline(path: &Path) -> Result<String> {
    let ext = ext_of(path);
    let Some(lang) = Lang::from_ext(&ext) else {
        bail!(
            "unsupported file extension '.{ext}' for outline_symbols — supported: rust, python, js/ts, go, c/c++, java, html/css, json, toml, yaml"
        );
    };
    let src = read_source(path)?;
    let Some((_, symbols, truncated)) = parse_symbols(&ext, &src) else {
        bail!("tree-sitter failed to load the {} grammar", lang.label());
    };
    let mut out = format!(
        "{} ({}) — {} symbol(s)\n",
        path.display(),
        lang.label(),
        symbols.len()
    );
    for s in &symbols {
        let indent = "  ".repeat(s.depth);
        let range = if s.end_line > s.line {
            format!("L{}-{}", s.line, s.end_line)
        } else {
            format!("L{}", s.line)
        };
        out.push_str(&format!("{indent}{} {} ({range})\n", s.kind, s.name));
        if let Some(doc) = &s.doc {
            out.push_str(&format!("{indent}  // {doc}\n"));
        }
    }
    if symbols.is_empty() {
        out.push_str("(no symbols found)\n");
    }
    if truncated {
        out.push_str(&format!(
            "[outline truncated at {MAX_OUTLINE_SYMBOLS} symbols — use ast_query to narrow]\n"
        ));
    }
    Ok(out.trim_end().to_string())
}

fn canonical_kind(kind: &str) -> String {
    let k = kind.trim().to_ascii_lowercase();
    match k.as_str() {
        "fn" | "func" | "function" | "def" => "function".into(),
        "mod" | "module" | "namespace" => "namespace".into(),
        "method" | "constructor" | "field" => k,
        "class" | "struct" | "enum" | "trait" | "interface" | "impl" | "type"
        | "const" | "static" | "macro" | "union" | "record" | "annotation" => k,
        "element" | "tag" | "script" | "style" | "rule" | "media" | "keyframes"
        | "at-rule" | "key" | "table" => k,
        other => other.to_string(),
    }
}

/// AST symbol query filtered by optional kind alias and maximum nesting
/// depth (0 = top-level declarations only).
pub fn ast_query(
    path: &Path,
    symbol_type: Option<&str>,
    depth: Option<usize>,
) -> Result<String> {
    let ext = ext_of(path);
    let Some(lang) = Lang::from_ext(&ext) else {
        bail!(
            "unsupported file extension '.{ext}' for ast_query — supported: rust, python, js/ts, go, c/c++, java, html/css, json, toml, yaml"
        );
    };
    let src = read_source(path)?;
    let Some((_, symbols, truncated)) = parse_symbols(&ext, &src) else {
        bail!("tree-sitter failed to load the {} grammar", lang.label());
    };
    let wanted = symbol_type.map(canonical_kind);
    let max_depth = depth.unwrap_or(usize::MAX);
    let filtered: Vec<&Symbol> = symbols
        .iter()
        .filter(|s| {
            s.depth <= max_depth
                && wanted
                    .as_deref()
                    .map(|w| canonical_kind(s.kind) == w)
                    .unwrap_or(true)
        })
        .collect();
    let mut out = format!(
        "{} ({}) — {} matching symbol(s)",
        path.display(),
        lang.label(),
        filtered.len()
    );
    if let Some(w) = &wanted {
        out.push_str(&format!(" [type={w}]"));
    }
    if depth.is_some() {
        out.push_str(&format!(" [depth<={max_depth}]"));
    }
    out.push('\n');
    for s in &filtered {
        let range = if s.end_line > s.line {
            format!("L{}-{}", s.line, s.end_line)
        } else {
            format!("L{}", s.line)
        };
        out.push_str(&format!(
            "{} {} ({range}) depth={}\n",
            s.kind, s.name, s.depth
        ));
        if let Some(doc) = &s.doc {
            out.push_str(&format!("  // {doc}\n"));
        }
        // Include a short source signature line for context, not the body.
        if let Some(line) = src.lines().nth(s.line - 1) {
            let sig: String = line.trim().chars().take(160).collect();
            if !sig.is_empty() {
                out.push_str(&format!("  {sig}\n"));
            }
        }
    }
    if filtered.is_empty() {
        let mut kinds: Vec<&str> = symbols.iter().map(|s| s.kind).collect();
        kinds.sort_unstable();
        kinds.dedup();
        out.push_str(&format!(
            "(no matching symbols; available kinds: {})\n",
            if kinds.is_empty() {
                "none".to_string()
            } else {
                kinds.join(", ")
            }
        ));
    }
    if truncated {
        out.push_str("[results truncated — use ast_query type/depth filters]\n");
    }
    Ok(out.trim_end().to_string())
}

/// Search a file or directory tree for declarations whose name contains
/// `query` (case-insensitive). Returns `file:line: signature` lines.
pub fn search(
    cwd: &Path,
    root: &Path,
    query: &str,
    file_filter: Option<&dyn Fn(&Path) -> bool>,
) -> Result<String> {
    let needle = query.trim().to_lowercase();
    anyhow::ensure!(!needle.is_empty(), "query must not be empty");
    let mut hits: Vec<String> = Vec::new();
    let mut files_scanned = 0usize;
    let mut capped = false;

    let mut scan = |p: &Path| -> bool {
        if hits.len() >= MAX_HITS {
            capped = true;
            return false;
        }
        if !is_source_file(p) || file_filter.is_some_and(|allow| !allow(p)) {
            return true;
        }
        let meta = match std::fs::metadata(p) {
            Ok(m) if m.len() <= MAX_FILE_BYTES && m.is_file() => m,
            _ => return true,
        };
        let _ = meta;
        let raw = match std::fs::read(p) {
            Ok(r) if !r.contains(&0u8) => r,
            _ => return true,
        };
        files_scanned += 1;
        let text = String::from_utf8_lossy(&raw);
        let rel = p.strip_prefix(cwd).unwrap_or(p).display().to_string();
        let ext = ext_of(p);
        let symbols = parse_symbols(&ext, &text).map(|(_, syms, _)| syms);
        if let Some(symbols) = symbols {
            for sym in symbols {
                if sym.name.to_lowercase().contains(&needle) {
                    let sig = text
                        .lines()
                        .nth(sym.line.saturating_sub(1))
                        .map(|l| clip(l.trim()))
                        .unwrap_or_else(|| format!("{} {}", sym.kind, sym.name));
                    hits.push(format!("{}:{}: {}", rel, sym.line, sig));
                    if hits.len() >= MAX_HITS {
                        capped = true;
                        break;
                    }
                }
            }
        } else {
            for (i, line) in text.lines().enumerate() {
                if let Some(name) = symbol_name(line) {
                    if name.to_lowercase().contains(&needle) {
                        hits.push(format!("{}:{}: {}", rel, i + 1, clip(line.trim())));
                        if hits.len() >= MAX_HITS {
                            capped = true;
                            break;
                        }
                    }
                }
            }
        }
        true
    };

    if root.is_file() {
        scan(root);
    } else {
        crate::tools::walk_files(root, &mut scan);
    }

    if hits.is_empty() {
        return Ok(format!(
            "no symbols matching '{query}' ({files_scanned} source files scanned)"
        ));
    }
    let mut out = hits.join("\n");
    if capped {
        out.push_str("\n[hit limit reached — narrow the query or pass path]");
    } else {
        out.push_str(&format!("\n({} match(es))", hits.len()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_common_declarations() {
        assert_eq!(symbol_name("pub async fn build_system_prompt(x: u8) {"), Some("build_system_prompt"));
        assert_eq!(symbol_name("fn main() {"), Some("main"));
        assert_eq!(symbol_name("pub struct Agent {"), Some("Agent"));
        assert_eq!(symbol_name("  def load(self):"), Some("load"));
        assert_eq!(symbol_name("class Handler(Base):"), Some("Handler"));
        assert_eq!(symbol_name("export function render() {"), Some("render"));
        assert_eq!(symbol_name("func (s *Server) Start() error {"), Some("Start"));
        assert_eq!(symbol_name("  foo(a, b) {"), Some("foo"));
        assert_eq!(symbol_name("my_func() {"), Some("my_func"));
        assert_eq!(symbol_name("// fn commented_out()"), None);
        assert_eq!(symbol_name("if (ready) {"), None);
    }

    #[test]
    fn search_finds_symbols_and_honors_filter() {
        let dir = std::env::temp_dir().join(format!("lc-symbols-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("src/lib.rs"),
            "pub struct Widget {}\npub fn build_widget() {\n    let x = 1;\n}\n",
        )
        .unwrap();
        std::fs::write(dir.join("notes.md"), "fn build_widget_in_markdown() {}\n").unwrap();
        let all = search(&dir, &dir, "widget", None).unwrap();
        assert!(all.contains("src/lib.rs:1: pub struct Widget"), "{all}");
        assert!(all.contains("src/lib.rs:2: pub fn build_widget"), "{all}");
        assert!(!all.contains("notes.md"), "{all}");
        let denied = search(&dir, &dir, "widget", Some(&|_| false)).unwrap();
        assert!(denied.contains("no symbols"), "{denied}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn ast_outline_and_query_parse_multiple_languages() {
        let dir = std::env::temp_dir().join(format!("lc-ast-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let rs = dir.join("lib.rs");
        std::fs::write(
            &rs,
            "/// A widget.\npub struct Widget {\n    value: u32,\n}\n\nimpl Widget {\n    pub fn render(&self) -> u32 {\n        self.value\n    }\n}\n",
        )
        .unwrap();
        let out = outline(&rs).unwrap();
        assert!(out.contains("struct Widget (L2-4)"), "{out}");
        assert!(out.contains("impl Widget (L6-10)"), "{out}");
        assert!(out.contains("function render (L7-9)"), "{out}");
        assert!(out.contains("// A widget."), "{out}");
        let only_structs = ast_query(&rs, Some("struct"), Some(0)).unwrap();
        assert!(only_structs.contains("struct Widget"), "{only_structs}");
        assert!(!only_structs.contains("render"), "{only_structs}");

        let py = dir.join("app.py");
        std::fs::write(
            &py,
            "\"\"\"Module doc.\"\"\"\nclass Server:\n    \"\"\"Handles requests.\"\"\"\n    def start(self):\n        pass\n",
        )
        .unwrap();
        let py_out = outline(&py).unwrap();
        assert!(py_out.contains("class Server"), "{py_out}");
        assert!(py_out.contains("function start"), "{py_out}");
        assert!(py_out.contains("Handles requests."), "{py_out}");

        let ts = dir.join("app.ts");
        std::fs::write(
            &ts,
            "export interface User { id: number }\nexport class Service {\n  load(id: number) { return id; }\n}\nconst helper = () => 1;\n",
        )
        .unwrap();
        let ts_out = outline(&ts).unwrap();
        assert!(ts_out.contains("interface User"), "{ts_out}");
        assert!(ts_out.contains("class Service"), "{ts_out}");
        assert!(ts_out.contains("method load"), "{ts_out}");
        assert!(ts_out.contains("function helper"), "{ts_out}");

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn ast_outline_rejects_unknown_extension() {
        let p = std::env::temp_dir().join(format!("lc-ast-x-{}.unknown", std::process::id()));
        std::fs::write(&p, "hello").unwrap();
        let err = outline(&p).unwrap_err().to_string();
        assert!(err.contains("unsupported"), "{err}");
        std::fs::remove_file(&p).ok();
    }
}
