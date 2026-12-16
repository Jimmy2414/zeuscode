//! Document bookkeeping for LSP: file URIs, UTF-16 columns, versions and batched changes.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// `C:\a b\x.ino` → `file:///C:/a%20b/x.ino` (UTF-8 percent-encoding).
pub fn path_to_uri(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file:///");
    for b in s.trim_start_matches('/').bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    Some(PathBuf::from(String::from_utf8(out).ok()?.replace('/', "\\")))
}

pub fn char_col_to_utf16(line: &str, char_col: u32) -> u32 {
    line.chars().take(char_col as usize).map(|c| c.len_utf16() as u32).sum()
}

pub fn utf16_to_char_col(line: &str, utf16: u32) -> u32 {
    let mut units = 0;
    let mut chars = 0;
    for c in line.chars() {
        if units >= utf16 {
            break;
        }
        units += c.len_utf16() as u32;
        chars += 1;
    }
    chars
}

pub fn lsp_language_id(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "ino" | "cpp" | "cc" | "c" | "h" | "hpp" => "cpp",
        "js" | "mjs" | "cjs" => "javascript",
        "jsx" => "javascriptreact",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "typescriptreact",
        _ => return None,
    })
}

/// Groups keystrokes: one `didChange` once the user paused for `delay`.
#[derive(Debug)]
pub struct ChangeBatcher {
    delay: Duration,
    last_edit: Option<Instant>,
}

impl ChangeBatcher {
    pub fn new(delay: Duration) -> Self {
        Self { delay, last_edit: None }
    }

    pub fn edited(&mut self, now: Instant) {
        self.last_edit = Some(now);
    }

    pub fn due(&mut self, now: Instant) -> bool {
        match self.last_edit {
            Some(t) if now.duration_since(t) >= self.delay => {
                self.last_edit = None;
                true
            }
            _ => false,
        }
    }

    /// Send now (before save or compile) if anything is pending.
    pub fn flush_now(&mut self) -> bool {
        self.last_edit.take().is_some()
    }
}

#[derive(Debug, Default)]
pub struct OpenDocs {
    versions: HashMap<String, i32>,
}

impl OpenDocs {
    pub fn open(&mut self, uri: &str) -> Option<i32> {
        if self.versions.contains_key(uri) {
            return None;
        }
        self.versions.insert(uri.to_string(), 1);
        Some(1)
    }

    pub fn next_version(&mut self, uri: &str) -> i32 {
        let v = self.versions.entry(uri.to_string()).or_insert(0);
        *v += 1;
        *v
    }

    pub fn close(&mut self, uri: &str) -> bool {
        self.versions.remove(uri).is_some()
    }

    pub fn is_open(&self, uri: &str) -> bool {
        self.versions.contains_key(uri)
    }
}

/// A `contentChanges` entry replacing all of `old` with `new`. It carries a range because
/// arduino-language-server (incremental sync) crashes on range-less changes; full-sync servers accept it too.
pub fn whole_document_change(old: &str, new: &str) -> serde_json::Value {
    let line = old.matches('\n').count();
    let last = old.rsplit('\n').next().unwrap_or("");
    let character: usize = last.chars().map(char::len_utf16).sum();
    serde_json::json!({
        "range": {"start": {"line": 0, "character": 0}, "end": {"line": line, "character": character}},
        "text": new
    })
}

/// The diagnostics of a publishDiagnostics notification. Entries are read one by one and extras
/// we never show (relatedInformation, data) are dropped first, so one odd field can't hide the rest.
pub fn parse_diagnostics(params: &serde_json::Value) -> Vec<lsp_types::Diagnostic> {
    let Some(list) = params.get("diagnostics").and_then(serde_json::Value::as_array) else { return Vec::new() };
    list.iter()
        .filter_map(|d| {
            let mut d = d.clone();
            if let Some(o) = d.as_object_mut() {
                o.remove("relatedInformation");
                o.remove("data");
                o.remove("codeDescription");
            }
            serde_json::from_value(d).ok()
        })
        .collect()
}

/// A diagnostic span the editor can draw: an empty span becomes one character, kept inside the line.
pub fn visible_span(line_chars: u32, start: u32, end: u32) -> (u32, u32) {
    if end > start {
        return (start, end);
    }
    if start < line_chars {
        (start, start + 1)
    } else if line_chars > 0 {
        (line_chars - 1, line_chars)
    } else {
        (0, 0)
    }
}

/// The identifier the cursor is at the end of (letters, digits, `_`).
pub fn word_before(line_to_cursor: &str) -> &str {
    let start = line_to_cursor
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphanumeric() || *c == '_')
        .last()
        .map_or(line_to_cursor.len(), |(i, _)| i);
    &line_to_cursor[start..]
}

/// Servers send every candidate and leave filtering to the client: keep the ones that start with
/// `prefix` (case-insensitive, ignoring a leading `.` in filterText), ordered like the server asked.
pub fn filter_completions(items: Vec<lsp_types::CompletionItem>, prefix: &str) -> Vec<lsp_types::CompletionItem> {
    let prefix = prefix.to_lowercase();
    let mut kept: Vec<_> = items
        .into_iter()
        .filter(|i| {
            let text = i.filter_text.as_deref().unwrap_or(&i.label);
            let text = text.trim_start_matches(|c: char| !(c.is_alphanumeric() || c == '_'));
            text.to_lowercase().starts_with(&prefix)
        })
        .collect();
    kept.sort_by(|a, b| {
        let key = |i: &lsp_types::CompletionItem| (i.sort_text.clone().unwrap_or_else(|| i.label.clone()), i.label.clone());
        key(a).cmp(&key(b))
    });
    kept
}

/// Gives every item without a textEdit one that replaces just the word being typed
/// (`line`, chars `word_start..cursor`, editor columns). Without it the editor would replace from
/// where its menu opened (e.g. all of `nombre.toU`) or append insertText after the typed prefix.
pub fn with_word_edits(
    items: Vec<lsp_types::CompletionItem>,
    line: u32,
    word_start: u32,
    cursor: u32,
) -> Vec<lsp_types::CompletionItem> {
    let range = lsp_types::Range::new(lsp_types::Position::new(line, word_start), lsp_types::Position::new(line, cursor));
    items
        .into_iter()
        .map(|mut item| {
            if item.text_edit.is_none() {
                let text = item.insert_text.take().unwrap_or_else(|| item.label.clone());
                item.text_edit = Some(lsp_types::CompletionTextEdit::Edit(lsp_types::TextEdit::new(range, text)));
            }
            item
        })
        .collect()
}

/// LSP position (line, UTF-16 column) of char index `at` in `text`.
fn utf16_position(text: &[char], at: usize) -> serde_json::Value {
    let (mut line, mut col) = (0u32, 0u32);
    for c in &text[..at] {
        if *c == '\n' {
            line += 1;
            col = 0;
        } else {
            col += c.len_utf16() as u32;
        }
    }
    serde_json::json!({"line": line, "character": col})
}

/// The smallest ranged `contentChanges` entry turning `old` into `new` (common prefix and suffix
/// kept). Cheap enough to send on every keystroke; never splits a `\r\n`.
pub fn minimal_change(old: &str, new: &str) -> serde_json::Value {
    let (o, n): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let mut p = o.iter().zip(&n).take_while(|(a, b)| a == b).count();
    if p > 0 && o[p - 1] == '\r' {
        p -= 1;
    }
    let max_s = o.len().min(n.len()) - p;
    let mut s = o.iter().rev().zip(n.iter().rev()).take(max_s).take_while(|(a, b)| a == b).count();
    let end = o.len() - s;
    if s > 0 && o[end] == '\n' && end > p && o[end - 1] == '\r' {
        s -= 1;
    }
    let end = o.len() - s;
    let text: String = n[p..n.len() - s].iter().collect();
    serde_json::json!({
        "range": {"start": utf16_position(&o, p), "end": utf16_position(&o, end)},
        "text": text
    })
}

/// What to send for a document after [`DocTable::sync`].
#[derive(Debug)]
pub enum Sync {
    /// didOpen with the current text.
    Open { version: i32 },
    /// didChange with one minimal ranged change.
    Change { version: i32, change: serde_json::Value },
    /// The server already has this text.
    Same,
}

struct Doc {
    pid: u32,
    version: i32,
    text: String,
}

/// Which text each server has for each open document (by URI).
#[derive(Default)]
pub struct DocTable {
    docs: std::collections::HashMap<String, Doc>,
}

impl DocTable {
    /// Brings server `pid` up to `text` for `uri`. A different server than last time gets a didOpen.
    pub fn sync(&mut self, uri: &str, pid: u32, text: &str) -> Sync {
        match self.docs.get_mut(uri) {
            Some(d) if d.pid == pid => {
                if d.text == text {
                    return Sync::Same;
                }
                d.version += 1;
                let change = minimal_change(&d.text, text);
                d.text = text.to_string();
                Sync::Change { version: d.version, change }
            }
            _ => {
                self.docs.insert(uri.to_string(), Doc { pid, version: 1, text: text.to_string() });
                Sync::Open { version: 1 }
            }
        }
    }

    /// The tab closed: returns the server to send didClose to.
    pub fn close(&mut self, uri: &str) -> Option<u32> {
        self.docs.remove(uri).map(|d| d.pid)
    }

    /// Server `pid` is gone: drops its documents and returns their URIs.
    pub fn forget(&mut self, pid: u32) -> Vec<String> {
        let uris: Vec<String> = self.docs.iter().filter(|(_, d)| d.pid == pid).map(|(u, _)| u.clone()).collect();
        for u in &uris {
            self.docs.remove(u);
        }
        uris
    }

    pub fn clear(&mut self) {
        self.docs.clear();
    }
}
