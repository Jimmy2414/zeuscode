//! Inline `console.log` (like Quokka), server side: ZeusCode runs node with a `--require` hook
//! (`assets/zeus-console.cjs`) that writes one JSON line per console call to a temp file; here those
//! lines become "last value per (file, line)", ready to draw at the end of each line.
//! The user's project is never touched.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// The hook, embedded in ZeusCode and written to its tools folder.
pub const HOOK_JS: &str = include_str!("../../assets/zeus-console.cjs");
const HOOK_NAME: &str = "zeus-console.cjs";
const MAX_FILES: usize = 200;

/// Which runs get the hook: a file run, and the long-running scripts (`dev`, `start`, `serve*`).
/// Builds, tests and linters run without it (less noise, and some limit NODE_OPTIONS).
pub fn hooked(script: Option<&str>) -> bool {
    match script {
        None => true,
        Some(s) => s == "dev" || s == "start" || s.starts_with("serve"),
    }
}

/// `existing` NODE_OPTIONS plus the hook. NODE_OPTIONS reads `\` as an escape inside quotes,
/// so the path goes with `/` (Windows accepts both).
pub fn node_options(existing: Option<&str>, hook: &Path) -> String {
    let hook = hook.to_string_lossy().replace('\\', "/");
    let ours = format!("--enable-source-maps --require \"{hook}\"");
    match existing.map(str::trim).filter(|e| !e.is_empty()) {
        Some(e) => format!("{e} {ours}"),
        None => ours,
    }
}

/// Writes the hook to `dir` only when its content changed (it runs on every ▶).
pub fn install_hook(dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let p = dir.join(HOOK_NAME);
    if std::fs::read_to_string(&p).ok().as_deref() != Some(HOOK_JS) {
        std::fs::write(&p, HOOK_JS)?;
    }
    Ok(p)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Log,
    Info,
    Warn,
    Error,
    Debug,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    pub file: PathBuf,
    pub line: u32,
    pub level: Level,
    pub text: String,
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() && s.is_char_boundary(i + 3) {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn is_absolute(p: &str) -> bool {
    let b = p.as_bytes();
    (b.len() > 2 && b[1] == b':' && b[0].is_ascii_alphabetic()) || p.starts_with('\\') || p.starts_with('/')
}

/// Turns a stack-frame path into the user's real file. Bundler forms (`webpack-internal:///(rsc)/./x`,
/// `[project]/x`, `turbopack:///[project]/x`) are relative to the project; node internals, packages
/// and build output (`node_modules`, `.next`) are not the user's code → `None`.
pub fn normalize_frame(path: &str, root: &Path) -> Option<PathBuf> {
    let p = path.trim();
    if p.is_empty() || p.starts_with("node:") || p.starts_with("internal/") {
        return None;
    }
    let rel_or_abs: String = if let Some(rest) = p.strip_prefix("file:///") {
        percent_decode(rest)
    } else if let Some(rest) = p.strip_prefix("webpack-internal:///").or_else(|| p.strip_prefix("webpack:///")) {
        // "(rsc)/./app/page.tsx" → "app/page.tsx"
        let rest = if rest.starts_with('(') { rest.split_once(")/").map(|(_, r)| r).unwrap_or(rest) } else { rest };
        rest.trim_start_matches("./").to_string()
    } else if let Some(rest) = p.strip_prefix("turbopack:///").map(|r| r.trim_start_matches("[project]/")) {
        rest.to_string()
    } else if let Some(rest) = p.strip_prefix("[project]/") {
        rest.to_string()
    } else {
        p.to_string()
    };
    let native = rel_or_abs.replace('/', "\\");
    let full = if is_absolute(&rel_or_abs) { PathBuf::from(native) } else { root.join(native) };
    let hidden = full.components().any(|c| {
        let c = c.as_os_str();
        c == "node_modules" || c == ".next"
    });
    (!hidden).then_some(full)
}

fn level_of(s: &str) -> Level {
    match s {
        "info" => Level::Info,
        "warn" => Level::Warn,
        "error" => Level::Error,
        "debug" => Level::Debug,
        _ => Level::Log,
    }
}

/// One JSON object per line, as the hook writes them; bad lines and non-user frames are skipped.
pub fn parse_ndjson(chunk: &str, root: &Path) -> Vec<LogLine> {
    chunk
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|v| {
            let file = normalize_frame(v.get("file")?.as_str()?, root)?;
            let line = v.get("line")?.as_u64()? as u32;
            let level = level_of(v.get("level").and_then(|l| l.as_str()).unwrap_or("log"));
            let text = v.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string();
            Some(LogLine { file, line, level, text })
        })
        .collect()
}

fn key(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").to_lowercase()
}

/// The last value per (file, line), with how many times that line printed.
#[derive(Debug, Default)]
pub struct LogStore {
    files: HashMap<String, BTreeMap<u32, (LogLine, u32)>>,
}

impl LogStore {
    pub fn push(&mut self, l: LogLine) {
        let k = key(&l.file);
        if !self.files.contains_key(&k) && self.files.len() >= MAX_FILES {
            return;
        }
        let lines = self.files.entry(k).or_default();
        let count = lines.get(&l.line).map(|(_, n)| n + 1).unwrap_or(1);
        lines.insert(l.line, (l, count));
    }

    pub fn get(&self, file: &Path, line: u32) -> Option<(&LogLine, u32)> {
        self.files.get(&key(file))?.get(&line).map(|(l, n)| (l, *n))
    }

    /// `(line, text to draw, level)` for one file, by line.
    pub fn for_file(&self, file: &Path) -> Vec<(u32, String, Level)> {
        let Some(lines) = self.files.get(&key(file)) else { return Vec::new() };
        lines
            .iter()
            .map(|(n, (l, count))| {
                // A colored mark first: the inlay text is muted like a comment, so `// →` read as one.
                let mark = match l.level {
                    Level::Error => "❌",
                    Level::Warn => "⚠️",
                    _ => "🔹",
                };
                let times = if *count > 1 { format!(" ×{count}") } else { String::new() };
                (*n, format!("{mark} {}{times}", l.text), l.level)
            })
            .collect()
    }

    pub fn clear_line(&mut self, file: &Path, line: u32) {
        if let Some(lines) = self.files.get_mut(&key(file)) {
            lines.remove(&line);
        }
    }

    pub fn clear_file(&mut self, file: &Path) {
        self.files.remove(&key(file));
    }

    pub fn clear(&mut self) {
        self.files.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.files.values().all(|l| l.is_empty())
    }
}

/// Follows `path` (it may not exist yet) every 100 ms and sends the new complete lines; a line half
/// written is kept until its `\n` arrives. Ends when `stop` is set or the receiver is dropped.
pub fn tail(path: PathBuf, stop: std::sync::Arc<std::sync::atomic::AtomicBool>) -> std::sync::mpsc::Receiver<String> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut pos: u64 = 0;
        let mut pending: Vec<u8> = Vec::new();
        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
            if let Ok(mut f) = std::fs::File::open(&path) {
                let len = f.metadata().map(|m| m.len()).unwrap_or(0);
                if len < pos {
                    pos = 0; // the file was recreated
                    pending.clear();
                }
                if len > pos && f.seek(SeekFrom::Start(pos)).is_ok() {
                    let mut buf = Vec::new();
                    if let Ok(n) = (&mut f).take(len - pos).read_to_end(&mut buf) {
                        pos += n as u64;
                        pending.extend_from_slice(&buf);
                        if let Some(last_nl) = pending.iter().rposition(|b| *b == b'\n') {
                            let rest = pending.split_off(last_nl + 1);
                            let chunk = String::from_utf8_lossy(&pending).into_owned();
                            pending = rest;
                            if tx.send(chunk).is_err() {
                                return;
                            }
                        }
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    });
    rx
}

/// Console files left in `dir` by other ZeusCode runs (`zeus-console-<pid>-<n>.ndjson`, another pid),
/// e.g. after a crash; they are deleted when a run starts.
pub fn old_console_files(dir: &Path, own_pid: u32) -> Vec<PathBuf> {
    let own = format!("zeus-console-{own_pid}-");
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    name.starts_with("zeus-console-") && name.ends_with(".ndjson") && !name.starts_with(&own)
                })
                .collect()
        })
        .unwrap_or_default()
}
