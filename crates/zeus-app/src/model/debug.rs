//! 🐞 The debugger's breakpoints (F9), per file, and which files can be debugged with node.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn key(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").to_lowercase()
}

/// 1-based lines with a breakpoint, per file (case and slash style do not matter).
#[derive(Clone, Debug, Default)]
pub struct Breakpoints {
    files: BTreeMap<String, (PathBuf, BTreeSet<u32>)>,
}

impl Breakpoints {
    /// Adds the breakpoint, or removes it if it was there. `true` = it is on now.
    pub fn toggle(&mut self, path: &Path, line: u32) -> bool {
        let entry = self.files.entry(key(path)).or_insert_with(|| (path.to_path_buf(), BTreeSet::new()));
        let on = if entry.1.remove(&line) { false } else { entry.1.insert(line) };
        if entry.1.is_empty() {
            self.files.remove(&key(path));
        }
        on
    }

    pub fn lines(&self, path: &Path) -> Vec<u32> {
        self.files.get(&key(path)).map(|(_, l)| l.iter().copied().collect()).unwrap_or_default()
    }

    pub fn all(&self) -> Vec<(PathBuf, Vec<u32>)> {
        self.files.values().map(|(p, l)| (p.clone(), l.iter().copied().collect())).collect()
    }
}

/// Files node can run directly (node 24 also runs TypeScript by stripping the types).
pub fn can_debug(path: &Path) -> bool {
    matches!(path.extension().and_then(|e| e.to_str()), Some("js" | "mjs" | "cjs" | "ts" | "mts" | "cts"))
}
