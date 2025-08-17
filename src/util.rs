use std::fs;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use hex;

pub fn ensure_file_exists(path: &PathBuf) -> Result<()> {
    if !path.exists() {
        bail!("File not found: {}", path.display());
    }
    let md = fs::metadata(path).with_context(|| format!("metadata: {}", path.display()))?;
    if !md.is_file() {
        bail!("Not a regular file: {}", path.display());
    }
    Ok(())
}

pub fn fmt_bytes(bytes: &[u8], hex_only: bool) -> String {
    if bytes.is_empty() {
        return "<empty>".to_string();
    }

    if !hex_only {
        if let Ok(s) = std::str::from_utf8(bytes) {
            if is_mostly_printable(s) {
                return format!("\"{}\"", escape_control(s));
            }
        }
    }

    // fallback to hex
    let h = hex::encode(bytes);
    if bytes.len() > 64 {
        format!("0x{}.. ({} bytes)", &h[..64], bytes.len())
    } else {
        format!("0x{} ({} bytes)", h, bytes.len())
    }
}

fn is_mostly_printable(s: &str) -> bool {
    let total = s.chars().count().max(1);
    let printable = s
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
        .count();
    printable * 100 / total >= 90
}

fn escape_control(s: &str) -> String {
    s.chars()
        .flat_map(|c| match c {
            '\\' => Some("\\\\".to_string()),
            '"' => Some("\\\"".to_string()),
            '\n' => Some("\\n".to_string()),
            '\r' => Some("\\r".to_string()),
            '\t' => Some("\\t".to_string()),
            c if c.is_control() => Some(format!("\\u{{{:x}}}", c as u32)),
            c => Some(c.to_string()),
        })
        .collect()
}
