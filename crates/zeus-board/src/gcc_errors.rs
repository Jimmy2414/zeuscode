use std::path::PathBuf;
use zeus_core::{Diagnostic, Severity};

const KINDS: [(&str, Severity); 3] = [
    (": error: ", Severity::Error),
    (": warning: ", Severity::Warning),
    (": note: ", Severity::Note),
];

/// Splits `path:line:col` from the right, so drive letters and spaces in the path survive.
fn split_location(loc: &str) -> Option<(&str, u32, u32)> {
    let (rest, col) = loc.rsplit_once(':')?;
    let (path, line) = rest.rsplit_once(':')?;
    if path.is_empty() {
        return None;
    }
    Some((path, line.parse().ok()?, col.parse().ok()?))
}

fn parse_line(line: &str) -> Option<Diagnostic> {
    let mut best: Option<Diagnostic> = None;
    let mut best_pos = usize::MAX;
    for (marker, severity) in KINDS {
        let mut from = 0;
        while let Some(i) = line[from..].find(marker).map(|i| i + from) {
            if i < best_pos {
                if let Some((path, l, c)) = split_location(&line[..i]) {
                    best_pos = i;
                    best = Some(Diagnostic {
                        path: PathBuf::from(path),
                        line: l,
                        column: c,
                        severity,
                        message: line[i + marker.len()..].trim_end().to_string(),
                    });
                    break;
                }
            }
            from = i + 1;
        }
    }
    best
}

/// Diagnostics from gcc-style compiler output (`path:line:col: error: message`).
pub fn parse_gcc_errors(stderr: &str) -> Vec<Diagnostic> {
    stderr.lines().filter_map(|l| parse_line(l.trim_end_matches('\r'))).collect()
}
