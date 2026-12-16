//! The Map: the project's folders as a tree, and moving a folder without breaking imports.
//! A move is planned first (which files change and how), then applied (edits, then the rename),
//! and can be undone; undo never overwrites a file the user changed after the move.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use crate::model::search::SKIP_DIRS;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderNode {
    pub path: PathBuf,
    pub name: String,
    /// Files directly inside (not in subfolders).
    pub files: usize,
    /// Names of those files, sorted (case-insensitive): the Map shows them as chips to drag.
    pub file_names: Vec<String>,
    pub children: Vec<FolderNode>,
}

/// The folders under `root` (honoring `.gitignore` and skipping heavy folders), sorted by name.
pub fn folder_tree(root: &Path) -> FolderNode {
    let mut files: HashMap<PathBuf, Vec<String>> = HashMap::new();
    let mut dirs: Vec<PathBuf> = Vec::new();
    let walker = ignore::WalkBuilder::new(root)
        .hidden(false)
        .require_git(false)
        .filter_entry(|e| !(e.file_type().is_some_and(|t| t.is_dir()) && (SKIP_DIRS.iter().any(|d| e.file_name() == *d) || crate::model::files::is_chat_copies(e.path()))))
        .build();
    for e in walker.flatten() {
        let p = e.path().to_path_buf();
        if e.file_type().is_some_and(|t| t.is_dir()) {
            if p != root {
                dirs.push(p);
            }
        } else if let Some(parent) = p.parent() {
            files.entry(parent.to_path_buf()).or_default().push(e.file_name().to_string_lossy().into_owned());
        }
    }
    fn build(path: &Path, dirs: &[PathBuf], files: &HashMap<PathBuf, Vec<String>>) -> FolderNode {
        let mut children: Vec<FolderNode> =
            dirs.iter().filter(|d| d.parent() == Some(path)).map(|d| build(d, dirs, files)).collect();
        children.sort_by_key(|c| c.name.to_lowercase());
        FolderNode {
            path: path.to_path_buf(),
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            files: files.get(path).map_or(0, |v| v.len()),
            file_names: {
                let mut names = files.get(path).cloned().unwrap_or_default();
                names.sort_by_key(|n| n.to_lowercase());
                names
            },
            children,
        }
    }
    build(root, &dirs, &files)
}

/// Where `src` would end up inside `dest_parent`. `Err` is the locale key of the reason it can't move.
pub fn can_move(src: &Path, dest_parent: &Path) -> Result<PathBuf, &'static str> {
    if dest_parent.starts_with(src) {
        return Err("map.into_itself");
    }
    if src.parent() == Some(dest_parent) {
        return Err("map.same");
    }
    let name = src.file_name().ok_or("map.same")?;
    let new = dest_parent.join(name);
    if new.exists() {
        return Err("map.exists");
    }
    Ok(new)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEdit {
    /// The file's path before the move.
    pub path: PathBuf,
    /// The text the plan was made from; if the file changed since, the move is refused.
    pub old_text: String,
    pub new_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovePlan {
    pub src: PathBuf,
    pub dest: PathBuf,
    pub edits: Vec<FileEdit>,
    /// Why some imports could not be checked (shown before moving).
    pub unchecked: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoRecord {
    pub src: PathBuf,
    pub dest: PathBuf,
    /// Content before and after the move, by the file's path before the move.
    pub before: Vec<(PathBuf, String)>,
    pub after: Vec<(PathBuf, String)>,
}

/// Byte offset of an LSP position (UTF-16 column) in `text`.
fn offset(text: &str, line: u32, character: u32) -> usize {
    let mut start = 0;
    for _ in 0..line {
        match text[start..].find('\n') {
            Some(i) => start += i + 1,
            None => return text.len(),
        }
    }
    let end = text[start..].find('\n').map(|i| start + i).unwrap_or(text.len());
    let mut units = 0;
    for (i, ch) in text[start..end].char_indices() {
        if units >= character {
            return start + i;
        }
        units += ch.len_utf16() as u32;
    }
    end
}

fn apply_text_edits(text: &str, edits: &[serde_json::Value]) -> Option<String> {
    let mut spans: Vec<(usize, usize, String)> = Vec::new();
    for e in edits {
        let r = e.get("range")?;
        let pos = |k: &str| -> Option<(u32, u32)> {
            let p = r.get(k)?;
            Some((p.get("line")?.as_u64()? as u32, p.get("character")?.as_u64()? as u32))
        };
        let (sl, sc) = pos("start")?;
        let (el, ec) = pos("end")?;
        spans.push((offset(text, sl, sc), offset(text, el, ec), e.get("newText")?.as_str()?.to_string()));
    }
    spans.sort_by_key(|s| std::cmp::Reverse(s.0));
    let mut out = text.to_string();
    for (a, b, t) in spans {
        if a <= b && b <= out.len() {
            out.replace_range(a..b, &t);
        }
    }
    Some(out)
}

/// The files an LSP `WorkspaceEdit` changes, with their new text (`changes` and `documentChanges`).
pub fn workspace_edit_to_files(edit: &serde_json::Value, read: impl Fn(&Path) -> Option<String>) -> Vec<FileEdit> {
    let mut by_file: Vec<(PathBuf, Vec<serde_json::Value>)> = Vec::new();
    let mut add = |uri: &str, edits: &[serde_json::Value]| {
        if let Some(p) = zeus_lsp::document::uri_to_path(uri) {
            match by_file.iter_mut().find(|(q, _)| *q == p) {
                Some((_, v)) => v.extend_from_slice(edits),
                None => by_file.push((p, edits.to_vec())),
            }
        }
    };
    if let Some(changes) = edit.get("changes").and_then(|c| c.as_object()) {
        for (uri, edits) in changes {
            add(uri, edits.as_array().map(Vec::as_slice).unwrap_or(&[]));
        }
    }
    if let Some(docs) = edit.get("documentChanges").and_then(|d| d.as_array()) {
        for d in docs {
            if let (Some(uri), Some(edits)) = (d.pointer("/textDocument/uri").and_then(|u| u.as_str()), d.get("edits").and_then(|e| e.as_array())) {
                add(uri, edits);
            }
        }
    }
    by_file
        .into_iter()
        .filter_map(|(path, edits)| {
            let text = read(&path)?;
            let new_text = apply_text_edits(&text, &edits)?;
            (new_text != text).then_some(FileEdit { path, old_text: text, new_text })
        })
        .collect()
}

/// Removes `.` and resolves `..` without touching the disk.
fn lexical(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// `to` relative to the folder `from`, with `/`.
fn relative(from: &Path, to: &Path) -> String {
    let f: Vec<_> = from.components().collect();
    let t: Vec<_> = to.components().collect();
    let common = f.iter().zip(&t).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<String> = vec!["..".to_string(); f.len() - common];
    parts.extend(t[common..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned()));
    parts.join("/")
}

/// Where a path ends up after moving `src` to `dest`.
/// Where `p` is after `src` moved to `dest` (unchanged if it was not inside).
pub fn moved_path(p: &Path, src: &Path, dest: &Path) -> PathBuf {
    moved(p, src, dest)
}

fn moved(p: &Path, src: &Path, dest: &Path) -> PathBuf {
    match p.strip_prefix(src) {
        Ok(rest) => dest.join(rest),
        Err(_) => p.to_path_buf(),
    }
}

/// Rewrites relative `#include "…"` in C/C++/Arduino files so they still point to the same file.
pub fn include_edits(root: &Path, src: &Path, dest: &Path) -> Vec<FileEdit> {
    const EXT: &[&str] = &["ino", "h", "hpp", "c", "cpp", "cc"];
    let mut out = Vec::new();
    let walker = ignore::WalkBuilder::new(root)
        .hidden(false)
        .require_git(false)
        .filter_entry(|e| !(e.file_type().is_some_and(|t| t.is_dir()) && (SKIP_DIRS.iter().any(|d| e.file_name() == *d) || crate::model::files::is_chat_copies(e.path()))))
        .build();
    for e in walker.flatten() {
        let file = e.path();
        if !file.extension().and_then(|x| x.to_str()).is_some_and(|x| EXT.contains(&x.to_lowercase().as_str())) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(file) else { continue };
        let dir_old = file.parent().unwrap_or(root);
        let dir_new = moved(file, src, dest);
        let dir_new = dir_new.parent().unwrap_or(root);
        let mut changed = false;
        let mut new_text = String::with_capacity(text.len());
        for line in text.split_inclusive('\n') {
            let trimmed = line.trim_start();
            let rewritten = trimmed.strip_prefix("#include").and_then(|rest| {
                let open = rest.find('"')?;
                let close = open + 1 + rest[open + 1..].find('"')?;
                let inc = &rest[open + 1..close];
                let target_old = lexical(&dir_old.join(inc));
                if !target_old.exists() {
                    return None;
                }
                let target_new = moved(&target_old, src, dest);
                let rel = relative(dir_new, &target_new);
                if rel == inc.replace('\\', "/") {
                    return None;
                }
                let indent = &line[..line.len() - trimmed.len()];
                Some(format!("{indent}#include{}\"{rel}\"{}", &rest[..open], &rest[close + 1..]))
            });
            match rewritten {
                Some(l) => {
                    changed = true;
                    new_text.push_str(&l);
                }
                None => new_text.push_str(line),
            }
        }
        if changed {
            out.push(FileEdit { path: file.to_path_buf(), old_text: text.clone(), new_text });
        }
    }
    out
}

/// Writes the edits, then moves the folder; if the move fails, the edits are rolled back.
pub fn apply(plan: &MovePlan) -> std::io::Result<UndoRecord> {
    let mut before = Vec::new();
    let mut after = Vec::new();
    for e in &plan.edits {
        let old = std::fs::read_to_string(&e.path)?;
        if old != e.old_text {
            // Saved while the plan waited for Mover: writing the plan would drop that save.
            return Err(std::io::Error::other(format!("changed: {}", e.path.display())));
        }
        before.push((e.path.clone(), old));
    }
    let rollback = |done: &[(PathBuf, String)]| {
        for (p, old) in done {
            let _ = std::fs::write(p, old);
        }
    };
    for (i, e) in plan.edits.iter().enumerate() {
        if let Err(err) = std::fs::write(&e.path, &e.new_text) {
            rollback(&before[..i]);
            return Err(err);
        }
        after.push((e.path.clone(), e.new_text.clone()));
    }
    let renamed = plan.dest.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::rename(&plan.src, &plan.dest));
    if let Err(err) = renamed {
        rollback(&before);
        return Err(err);
    }
    Ok(UndoRecord { src: plan.src.clone(), dest: plan.dest.clone(), before, after })
}

/// Moves the folder back and restores the edited files that are still as the move left them.
/// Returns the files it did not touch because they changed after the move.
pub fn undo(rec: &UndoRecord) -> std::io::Result<Vec<PathBuf>> {
    if !rec.dest.exists() || rec.src.exists() {
        // Moved or re-created outside ZeusCode: saying "undone" would point tabs at the wrong folder.
        return Err(std::io::Error::other(format!("cannot move {} back", rec.dest.display())));
    }
    std::fs::rename(&rec.dest, &rec.src)?;
    let mut skipped = Vec::new();
    for ((path, old), (_, new)) in rec.before.iter().zip(&rec.after) {
        if std::fs::read_to_string(path).ok().as_deref() == Some(new.as_str()) {
            std::fs::write(path, old)?;
        } else {
            skipped.push(path.clone());
        }
    }
    Ok(skipped)
}

/// One line a move rewrites (for the "Imports que se actualizan solos" panel). `line` counts from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineChange {
    pub line: usize,
    pub before: String,
    pub after: String,
}

/// The lines that differ between `old` and `new`. Import rewrites keep the line count, so lines are
/// paired one to one; if the counts differ, pairing stops at the first extra line.
pub fn changed_lines(old: &str, new: &str) -> Vec<LineChange> {
    old.lines()
        .zip(new.lines())
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(i, (a, b))| LineChange { line: i + 1, before: a.trim_end().to_string(), after: b.trim_end().to_string() })
        .collect()
}
