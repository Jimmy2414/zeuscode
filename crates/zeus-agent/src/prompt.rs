//! Prompt parts → ACP content block JSON.

use std::path::Path;

use serde_json::{json, Value};

use crate::types::PromptPart;

/// Converts prompt parts to ACP `ContentBlock` JSON, in order.
/// Without `embedded_ok` (the agent's `promptCapabilities.embeddedContext`) resources become text blocks.
pub fn to_blocks(parts: &[PromptPart], embedded_ok: bool) -> Vec<Value> {
    parts
        .iter()
        .map(|p| match p {
            PromptPart::Text(t) => json!({"type": "text", "text": t}),
            PromptPart::File { path, unsaved_text: None } => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                json!({"type": "resource_link", "uri": file_uri(path), "name": name})
            }
            PromptPart::File { path, unsaved_text: Some(text) } => {
                if embedded_ok {
                    resource(file_uri(path), text)
                } else {
                    fenced(&path.to_string_lossy(), None, text)
                }
            }
            PromptPart::Image { mime, png } => {
                use base64::Engine as _;
                json!({"type": "image", "mimeType": mime, "data": base64::engine::general_purpose::STANDARD.encode(png)})
            }
            PromptPart::Selection { path, first_line, last_line, text } => {
                if embedded_ok {
                    resource(format!("{}#L{first_line}-{last_line}", file_uri(path)), text)
                } else {
                    fenced(&path.to_string_lossy(), Some((*first_line, *last_line)), text)
                }
            }
        })
        .collect()
}

fn resource(uri: String, text: &str) -> Value {
    json!({"type": "resource", "resource": {"uri": uri, "mimeType": "text/plain", "text": text}})
}

fn fenced(path: &str, lines: Option<(u32, u32)>, text: &str) -> Value {
    let head = match lines {
        Some((a, b)) => format!("{path}:{a}-{b}"),
        None => path.to_owned(),
    };
    json!({"type": "text", "text": format!("```{head}\n{text}\n```")})
}

/// `file:///C:/a%20b/x.ts`: forward slashes; everything but unreserved chars, `/` and `:` is percent-encoded (UTF-8).
fn file_uri(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file://");
    if !s.starts_with('/') {
        out.push('/');
    }
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' | b':' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}
