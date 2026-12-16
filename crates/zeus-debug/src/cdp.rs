//! Pure parts of the inspector protocol: the listening line, paused frames and variables.
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// `Debugger listening on ws://127.0.0.1:9229/uuid` → the WebSocket URL.
pub fn listening_url(line: &str) -> Option<String> {
    let i = line.find("ws://")?;
    Some(line[i..].split_whitespace().next()?.to_string())
}

/// A frame of the paused call stack. `line` is 1-based, like the editor's numbers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub id: String,
    pub function: String,
    pub path: Option<PathBuf>,
    pub line: u32,
    /// The objects holding its local and closure variables (scope order: local first).
    pub scopes: Vec<(String, String)>,
}

/// A variable: its name, a short value, and an object id when it can be expanded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Var {
    pub name: String,
    pub value: String,
    pub object: Option<String>,
}

/// `file:///C:/a%20b/x.js` → `C:\a b\x.js` (other URLs → None).
pub fn url_to_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file:///")?;
    let mut out = Vec::new();
    let b = rest.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&rest[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    Some(PathBuf::from(String::from_utf8_lossy(&out).replace('/', "\\")))
}

/// The `url` node uses for a file, for `Debugger.setBreakpointByUrl`.
pub fn path_to_url(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file:///");
    for c in s.bytes() {
        match c {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' | b':' => out.push(c as char),
            _ => out.push_str(&format!("%{c:02X}")),
        }
    }
    out
}

/// The frames of a `Debugger.paused` event; `scripts` maps scriptId → url.
pub fn paused_frames(params: &Value, scripts: &HashMap<String, String>) -> Vec<Frame> {
    params["callFrames"]
        .as_array()
        .map(|frames| {
            frames
                .iter()
                .map(|f| {
                    let script = f["location"]["scriptId"].as_str().unwrap_or_default();
                    let url = f["url"].as_str().filter(|u| !u.is_empty()).map(str::to_string).or_else(|| scripts.get(script).cloned());
                    let scopes = f["scopeChain"]
                        .as_array()
                        .map(|s| {
                            s.iter()
                                .filter(|sc| matches!(sc["type"].as_str(), Some("local" | "closure" | "block" | "catch")))
                                .filter_map(|sc| Some((sc["type"].as_str()?.to_string(), sc["object"]["objectId"].as_str()?.to_string())))
                                .collect()
                        })
                        .unwrap_or_default();
                    let name = f["functionName"].as_str().unwrap_or_default();
                    Frame {
                        id: f["callFrameId"].as_str().unwrap_or_default().to_string(),
                        function: if name.is_empty() { "(anónima)".to_string() } else { name.to_string() },
                        path: url.as_deref().and_then(url_to_path),
                        line: f["location"]["lineNumber"].as_u64().unwrap_or(0) as u32 + 1,
                        scopes,
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A RemoteObject as short text: `42`, `"hola"`, `Array(3)`, `{…}`.
fn short(v: &Value) -> String {
    match v["type"].as_str() {
        Some("string") => format!("\"{}\"", v["value"].as_str().unwrap_or_default()),
        Some("undefined") => "undefined".to_string(),
        Some("function") => "ƒ".to_string(),
        Some("object") if v["subtype"].as_str() == Some("null") => "null".to_string(),
        _ => v["description"].as_str().map(str::to_string).or_else(|| v.get("value").map(|x| x.to_string())).unwrap_or_default(),
    }
}

/// The variables of a `Runtime.getProperties` result (own properties, no internals).
pub fn variables(result: &Value) -> Vec<Var> {
    result["result"]
        .as_array()
        .map(|props| {
            props
                .iter()
                .filter(|p| !p["name"].as_str().unwrap_or("").starts_with("[["))
                .map(|p| {
                    let v = &p["value"];
                    let value = short(v);
                    Var {
                        name: p["name"].as_str().unwrap_or_default().to_string(),
                        // A `let` not reached yet (or a getter) has no value: say so.
                        value: if value.is_empty() { "—".to_string() } else { value },
                        object: v["objectId"].as_str().filter(|_| v["type"].as_str() == Some("object")).map(str::to_string),
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}
