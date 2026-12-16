//! Search in the whole project (Ctrl+Shift+F): honors `.gitignore`, skips heavy folders, binaries and
//! big files, stops at `MAX_HITS`, and can be cancelled (runs off the UI thread).

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use regex::{Regex, RegexBuilder};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SearchOpts {
    pub case: bool,
    pub word: bool,
    pub regex: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub path: PathBuf,
    /// 1-based.
    pub line: u32,
    /// The line, without its indentation, cut to `MAX_LINE` chars around the first match.
    pub text: String,
    /// Byte ranges of the matches inside `text`.
    pub ranges: Vec<Range<usize>>,
}

pub const MAX_HITS: usize = 2000;
const MAX_LINE: usize = 300;
const MAX_FILE: u64 = 1024 * 1024;
pub const SKIP_DIRS: &[&str] = &["node_modules", ".git", "target", ".next", "dist"];

pub fn build_matcher(query: &str, opts: SearchOpts) -> Result<Regex, String> {
    let body = if opts.regex { query.to_string() } else { regex::escape(query) };
    let pattern = if opts.word { format!(r"\b(?:{body})\b") } else { body };
    RegexBuilder::new(&pattern).case_insensitive(!opts.case).build().map_err(|e| e.to_string())
}

/// Why `query` cannot be searched (a bad or too large regex), as one short line; None when it can.
pub fn query_error(query: &str, opts: SearchOpts) -> Option<String> {
    build_matcher(query, opts).err().map(|e| e.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("regex").to_string())
}

/// Keeps a window of at most `MAX_LINE` chars that starts a little before the first match.
fn clip(line: &str, ranges: Vec<Range<usize>>) -> (String, Vec<Range<usize>>) {
    let indent = line.len() - line.trim_start().len();
    let line = line.trim_start().trim_end_matches(['\r', '\n']);
    let shift = |r: &Range<usize>| r.start.saturating_sub(indent)..r.end.saturating_sub(indent);
    let ranges: Vec<Range<usize>> = ranges.iter().map(shift).collect();
    if line.chars().count() <= MAX_LINE {
        return (line.to_string(), ranges);
    }
    let first = ranges.first().map(|r| r.start).unwrap_or(0);
    let mut start = first.saturating_sub(40);
    while !line.is_char_boundary(start) {
        start -= 1;
    }
    let text: String = line[start..].chars().take(MAX_LINE).collect();
    let end = start + text.len();
    let ranges = ranges
        .into_iter()
        .filter(|r| r.start >= start && r.end <= end)
        .map(|r| r.start - start..r.end - start)
        .collect();
    (text, ranges)
}

/// Returns the hits and whether it stopped at `MAX_HITS`.
pub fn search(root: &Path, query: &str, opts: SearchOpts, cancel: &AtomicBool) -> (Vec<Hit>, bool) {
    let mut hits = Vec::new();
    if query.is_empty() {
        return (hits, false);
    }
    let Ok(re) = build_matcher(query, opts) else { return (hits, false) };
    let walker = ignore::WalkBuilder::new(root)
        .hidden(false)
        .require_git(false)
        .sort_by_file_name(|a, b| a.cmp(b))
        .filter_entry(|e| !(e.file_type().is_some_and(|t| t.is_dir()) && (SKIP_DIRS.iter().any(|d| e.file_name() == *d) || crate::model::files::is_chat_copies(e.path()))))
        .build();
    for entry in walker.flatten() {
        if cancel.load(Ordering::Relaxed) {
            return (Vec::new(), false);
        }
        if !entry.file_type().is_some_and(|t| t.is_file()) || entry.metadata().map(|m| m.len() > MAX_FILE).unwrap_or(true) {
            continue;
        }
        let Ok(bytes) = std::fs::read(entry.path()) else { continue };
        if bytes[..bytes.len().min(8192)].contains(&0) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        for (i, line) in text.lines().enumerate() {
            let ranges: Vec<Range<usize>> = re.find_iter(line).map(|m| m.range()).filter(|r| !r.is_empty()).collect();
            if ranges.is_empty() {
                continue;
            }
            if hits.len() == MAX_HITS {
                return (hits, true);
            }
            let (text, ranges) = clip(line, ranges);
            hits.push(Hit { path: entry.path().to_path_buf(), line: i as u32 + 1, text, ranges });
        }
    }
    (hits, false)
}
