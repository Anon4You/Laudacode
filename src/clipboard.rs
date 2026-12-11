//! Clipboard writes without a platform crate.
//!
//! OSC 52 is tried first: recent Termux builds implement it, so /copy works
//! without Termux:API, and it also covers SSH sessions. Desktop helpers are
//! tried next because some terminals do not process OSC 52.

use std::io::{IsTerminal, Write};

/// Copy `text` to the system clipboard. Returns the backend that succeeded.
pub fn copy(text: &str) -> anyhow::Result<&'static str> {
    let mut osc52 = false;
    let mut stdout = std::io::stdout();
    if stdout.is_terminal() {
        let passthrough =
            std::env::var_os("TMUX").is_some() || std::env::var_os("STY").is_some();
        stdout.write_all(osc52_sequence(text, passthrough).as_bytes())?;
        stdout.flush()?;
        osc52 = true;
    }
    const BACKENDS: &[(&str, &[&str])] = &[
        ("termux-clipboard-set", &[]),
        ("wl-copy", &[]),
        ("xclip", &["-selection", "clipboard"]),
        ("xsel", &["--clipboard", "--input"]),
        ("pbcopy", &[]),
    ];
    for (cmd, args) in BACKENDS {
        let Ok(mut child) = std::process::Command::new(cmd)
            .args(*args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        else {
            continue;
        };
        if let Some(mut stdin) = child.stdin.take() {
            if stdin.write_all(text.as_bytes()).is_err() {
                let _ = child.wait();
                continue;
            }
        }
        if child.wait().map(|s| s.success()).unwrap_or(false) {
            return Ok(cmd);
        }
    }
    if osc52 {
        return Ok("OSC 52");
    }
    anyhow::bail!("no clipboard backend — run in a terminal or install wl-clipboard/xclip")
}

/// OSC 52 write. tmux and GNU screen need a DCS passthrough wrapper or the
/// sequence never reaches the terminal emulator.
fn osc52_sequence(text: &str, passthrough: bool) -> String {
    let seq = format!("\x1b]52;c;{}\x07", base64(text.as_bytes()));
    if passthrough {
        format!("\x1bPtmux;\x1b{seq}\x1b\\")
    } else {
        seq
    }
}

/// Standard base64 with padding. Kept here rather than pulling a crate for the
/// one place it is needed.
fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(char::from(T[(n >> 18) as usize & 63]));
        out.push(char::from(T[(n >> 12) as usize & 63]));
        out.push(if chunk.len() > 1 {
            char::from(T[(n >> 6) as usize & 63])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(T[n as usize & 63])
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{base64, osc52_sequence};

    #[test]
    fn base64_matches_known_vectors() {
        for (plain, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
            ("hello world", "aGVsbG8gd29ybGQ="),
        ] {
            assert_eq!(base64(plain.as_bytes()), encoded, "{plain:?}");
        }
        // Non-ASCII bytes must not be sliced as chars.
        assert_eq!(base64("é".as_bytes()), "w6k=");
    }

    #[test]
    fn osc52_sequence_wraps_for_tmux() {
        assert_eq!(osc52_sequence("hi", false), "\x1b]52;c;aGk=\x07");
        let wrapped = osc52_sequence("hi", true);
        assert!(wrapped.starts_with("\x1bPtmux;\x1b\x1b]52;c;aGk=\x07"));
        assert!(wrapped.ends_with("\x1b\\"));
    }
}
