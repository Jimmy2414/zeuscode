//! LSP base protocol: `Content-Length` framed JSON-RPC messages.
use serde_json::Value;

pub fn encode(msg: &Value) -> Vec<u8> {
    let body = msg.to_string();
    let mut out = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    out.extend_from_slice(body.as_bytes());
    out
}

/// Turns a byte stream into messages; keeps incomplete data for the next push.
#[derive(Debug, Default)]
pub struct Decoder {
    buf: Vec<u8>,
}

impl Decoder {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Result<Value, String>> {
        self.buf.extend_from_slice(bytes);
        let mut out = Vec::new();
        while let Some(end) = find(&self.buf, b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&self.buf[..end]).into_owned();
            let len = head.lines().find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.trim().eq_ignore_ascii_case("content-length").then(|| v.trim().parse::<usize>().ok()).flatten()
            });
            let Some(len) = len else {
                // A header block without a length: drop it and keep going.
                self.buf.drain(..end + 4);
                out.push(Err(format!("header without Content-Length: {head}")));
                continue;
            };
            let start = end + 4;
            if self.buf.len() < start + len {
                break;
            }
            let body: Vec<u8> = self.buf[start..start + len].to_vec();
            self.buf.drain(..start + len);
            out.push(serde_json::from_slice(&body).map_err(|e| e.to_string()));
        }
        out
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    Response { id: i64, result: Result<Value, String> },
    Notification { method: String, params: Value },
    /// A request from the server to us (needs an answer).
    Request { id: Value, method: String, params: Value },
}

pub fn classify(v: Value) -> Option<Incoming> {
    let method = v.get("method").and_then(Value::as_str).map(str::to_string);
    let params = v.get("params").cloned().unwrap_or(Value::Null);
    match (v.get("id").cloned(), method) {
        (Some(id), Some(method)) => Some(Incoming::Request { id, method, params }),
        (None, Some(method)) => Some(Incoming::Notification { method, params }),
        (Some(id), None) => {
            let id = id.as_i64()?;
            let result = match v.get("error") {
                Some(e) => Err(e.get("message").and_then(Value::as_str).unwrap_or("error").to_string()),
                None => Ok(v.get("result").cloned().unwrap_or(Value::Null)),
            };
            Some(Incoming::Response { id, result })
        }
        (None, None) => None,
    }
}
