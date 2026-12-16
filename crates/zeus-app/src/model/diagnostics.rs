use std::path::{Path, PathBuf};
use zeus_core::{Diagnostic, Severity};

/// A diagnostic placed in the editor (0-based positions).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorMark {
    pub line0: u32,
    pub col0: u32,
    pub end_col0: u32,
    pub severity: Severity,
    pub message: String,
}

fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").to_lowercase()
}

/// Where a diagnostic really belongs: absolute, and the build's `X.ino.cpp` copy mapped back to `X.ino`.
pub fn source_path(diag_path: &Path, sketch_dir: &Path) -> PathBuf {
    let abs = if diag_path.is_absolute() { diag_path.to_path_buf() } else { sketch_dir.join(diag_path) };
    let s = abs.to_string_lossy().replace('/', "\\");
    let build = format!("{}\\.zeuscode\\build\\sketch\\", sketch_dir.to_string_lossy().trim_end_matches('\\'));
    if s.to_lowercase().starts_with(&build.to_lowercase()) {
        let rest = &s[build.len()..];
        let rest = rest.strip_suffix(".cpp").filter(|r| r.to_lowercase().ends_with(".ino")).unwrap_or(rest);
        return sketch_dir.join(rest);
    }
    abs
}

/// The marks to draw in `path`, from all diagnostics of a compilation in `sketch_dir`.
pub fn marks_for(path: &Path, sketch_dir: &Path, diags: &[Diagnostic]) -> Vec<EditorMark> {
    let target = norm(path);
    diags
        .iter()
        .filter(|d| norm(&source_path(&d.path, sketch_dir)) == target)
        .map(|d| {
            let col0 = d.column.saturating_sub(1);
            EditorMark {
                line0: d.line.saturating_sub(1),
                col0,
                end_col0: col0 + 1,
                severity: d.severity,
                message: d.message.clone(),
            }
        })
        .collect()
}

pub fn first_error(diags: &[Diagnostic]) -> Option<&Diagnostic> {
    diags.iter().find(|d| d.severity == Severity::Error)
}
