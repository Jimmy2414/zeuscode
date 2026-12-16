//! 🌐 API client: requests in `.http` files (the format VS Code and JetBrains use), variables from
//! `.env` / `.env.local` and `@name = value` lines, run with Windows' `curl.exe`.
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub title: String,
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

const METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

/// The file's `@name = value` variables and its requests (separated by `###` lines).
pub fn parse_http(text: &str) -> (HashMap<String, String>, Vec<Request>) {
    let mut vars = HashMap::new();
    let mut reqs = Vec::new();
    let mut title = String::new();
    let mut cur: Option<Request> = None;
    let mut in_body = false;
    for line in text.lines() {
        let t = line.trim_end_matches('\r');
        if let Some(rest) = t.strip_prefix("###") {
            reqs.extend(cur.take());
            title = rest.trim().to_string();
            in_body = false;
            continue;
        }
        if cur.is_none() {
            if let Some(v) = t.strip_prefix('@') {
                if let Some((k, val)) = v.split_once('=') {
                    vars.insert(k.trim().to_string(), val.trim().to_string());
                }
                continue;
            }
            let mut parts = t.split_whitespace();
            if let (Some(m), Some(url)) = (parts.next(), parts.next()) {
                if METHODS.contains(&m.to_uppercase().as_str()) {
                    let t2 = if title.is_empty() { format!("{m} {url}") } else { std::mem::take(&mut title) };
                    cur = Some(Request { title: t2, method: m.to_uppercase(), url: url.to_string(), headers: Vec::new(), body: String::new() });
                }
            }
            continue;
        }
        let r = cur.as_mut().expect("checked above");
        if in_body {
            r.body.push_str(t);
            r.body.push('\n');
        } else if t.trim().is_empty() {
            in_body = true;
        } else if let Some((k, v)) = t.split_once(':') {
            r.headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    reqs.extend(cur);
    (vars, reqs)
}

/// `KEY=value` lines of a .env file (comments, `export` and quotes handled).
pub fn parse_env(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim();
            if l.is_empty() || l.starts_with('#') {
                return None;
            }
            let l = l.strip_prefix("export ").unwrap_or(l);
            let (k, v) = l.split_once('=')?;
            Some((k.trim().to_string(), v.trim().trim_matches(['"', '\'']).to_string()))
        })
        .collect()
}

/// `{{name}}` → its value; unknown names stay as they are.
pub fn substitute(s: &str, vars: &HashMap<String, String>) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i]);
        match rest[i + 2..].find("}}") {
            Some(j) => {
                let name = rest[i + 2..i + 2 + j].trim();
                match vars.get(name) {
                    Some(v) => out.push_str(v),
                    None => out.push_str(&rest[i..i + 4 + j]),
                }
                rest = &rest[i + 4 + j..];
            }
            None => {
                out.push_str(&rest[i..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub reason: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

/// `curl -i` output → status, headers and body (an interim `100 Continue` block is skipped).
pub fn parse_response(raw: &str) -> Response {
    let mut rest = raw;
    loop {
        let (head, body) = rest.split_once("\r\n\r\n").or_else(|| rest.split_once("\n\n")).unwrap_or((rest, ""));
        let mut lines = head.lines();
        let status_line = lines.next().unwrap_or_default();
        let mut parts = status_line.splitn(3, ' ');
        let _proto = parts.next();
        let status: u16 = parts.next().and_then(|c| c.parse().ok()).unwrap_or(0);
        if (100..200).contains(&status) && body.starts_with("HTTP/") {
            rest = body;
            continue;
        }
        let headers = lines.filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))).collect();
        return Response { status, reason: parts.next().unwrap_or_default().trim().to_string(), headers, body: body.to_string() };
    }
}

/// JSON bodies indented; anything else as it came.
pub fn pretty_body(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body).ok().and_then(|v| serde_json::to_string_pretty(&v).ok()).unwrap_or_else(|| body.to_string())
}
