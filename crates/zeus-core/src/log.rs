//! A small log file, `%LOCALAPPDATA%\ZeusCode\logs\zeuscode.log`, so "Reportar un problema" can
//! attach what happened. Starts over when it passes 1 MB. Never write secrets here (H-10).
use std::io::Write as _;
use std::path::PathBuf;

const MAX_BYTES: u64 = 1024 * 1024;

pub fn path() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("ZeusCode").join("logs").join("zeuscode.log")
}

/// Prepares the file (trimmed when too big) and logs panics with their place.
pub fn init(version: &str) {
    let p = path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::remove_file(&p);
    }
    line(&format!("ZeusCode {version} arrancó"));
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        line(&format!("PANIC: {info}"));
        previous(info);
    }));
}

/// Appends one line with the time (seconds since 1970, UTC).
pub fn line(text: &str) {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path()) {
        let _ = writeln!(f, "[{secs}] {}", text.replace('\n', " · "));
    }
}

/// The last `n` lines of the log.
pub fn tail(n: usize) -> Vec<String> {
    let text = std::fs::read_to_string(path()).unwrap_or_default();
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    lines[lines.len().saturating_sub(n)..].to_vec()
}
