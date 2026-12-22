use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileNode {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub children: Vec<FileNode>,
}

/// Folders never shown in the tree: heavy, generated or internal.
pub const HIDDEN: &[&str] = &[".git", ".zeuscode", "node_modules", "target", ".next", "dist"];

/// Claude Code's copies of the project (`.claude\worktrees`): hidden from the tree, the Map and Buscar.
pub fn is_chat_copies(dir: &Path) -> bool {
    dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("worktrees"))
        && dir.parent().and_then(|p| p.file_name()).is_some_and(|n| n.eq_ignore_ascii_case(".claude"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectKind {
    Sketch,
    Node,
    Other,
}

pub fn project_kind(root: &Path) -> ProjectKind {
    if zeus_board::check_sketch_layout(root).is_ok() {
        ProjectKind::Sketch
    } else if root.join("package.json").is_file() {
        ProjectKind::Node
    } else {
        ProjectKind::Other
    }
}

/// Every file of a scanned tree as (full path, path relative to `root` with `/`), for Ctrl+K.
pub fn flat_files(nodes: &[FileNode], root: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    fn walk(nodes: &[FileNode], root: &Path, out: &mut Vec<(PathBuf, String)>) {
        for n in nodes {
            if n.is_dir {
                walk(&n.children, root, out);
            } else {
                let rel = n.path.strip_prefix(root).unwrap_or(&n.path).to_string_lossy().replace('\\', "/");
                out.push((n.path.clone(), rel));
            }
        }
    }
    walk(nodes, root, &mut out);
    out
}

/// The folder tree, folders first, sorted case-insensitively, at most `max_entries` nodes.
pub fn scan(root: &Path, max_entries: usize) -> Vec<FileNode> {
    let mut budget = max_entries;
    scan_dir(root, &mut budget)
}

fn scan_dir(dir: &Path, budget: &mut usize) -> Vec<FileNode> {
    let Ok(read) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut entries: Vec<(String, PathBuf, bool)> = read
        .filter_map(|e| e.ok())
        .map(|e| {
            let path = e.path();
            let is_dir = path.is_dir();
            (e.file_name().to_string_lossy().into_owned(), path, is_dir)
        })
        .filter(|(name, path, is_dir)| !(*is_dir && (HIDDEN.contains(&name.as_str()) || is_chat_copies(path))))
        .collect();
    entries.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));

    let mut out = Vec::new();
    for (name, path, is_dir) in entries {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let children = if is_dir { scan_dir(&path, budget) } else { Vec::new() };
        out.push(FileNode { path, name, is_dir, children });
    }
    out
}

/// Absolute path without Windows' `\\?\` prefix (node, npm and many tools reject it).
pub fn real_path(path: &Path) -> PathBuf {
    let full = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let s = full.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => full,
    }
}

/// The tint of a file's icon in the tree, from its extension (as on the product page).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileTint {
    Cyan,
    Yellow,
    Orange,
    Violet,
    Muted,
    Green,
    Plain,
}

pub fn file_tint(name: &str) -> FileTint {
    let ext = Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "ts" | "tsx" | "mts" | "cts" => FileTint::Cyan,
        "js" | "jsx" | "mjs" | "cjs" => FileTint::Yellow,
        "json" => FileTint::Orange,
        "css" | "scss" => FileTint::Violet,
        "md" | "mdx" => FileTint::Muted,
        "ino" | "cpp" | "c" | "h" | "hpp" => FileTint::Green,
        _ => FileTint::Plain,
    }
}
