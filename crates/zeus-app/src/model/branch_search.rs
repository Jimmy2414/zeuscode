//! The branch picker of Git: local branches and the remote ones not yet local (without `origin/`),
//! filtered by every word typed (any case, any order). Capped so huge repos stay fast.

/// (name, only on the remote)
pub fn search_branches(query: &str, local: &[String], remote: &[String], limit: usize) -> Vec<(String, bool)> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let matches = |name: &str| {
        let low = name.to_lowercase();
        words.iter().all(|w| low.contains(w.as_str()))
    };
    let mut out: Vec<(String, bool)> = local.iter().filter(|b| matches(b)).map(|b| (b.clone(), false)).collect();
    for r in remote {
        let name = r.split_once('/').map(|(_, n)| n).unwrap_or(r);
        if matches(name) && !local.iter().any(|l| l == name) && !out.iter().any(|(o, _)| o == name) {
            out.push((name.to_string(), true));
        }
    }
    out.truncate(limit);
    out
}

/// The other folder (worktree) where `branch` is already open, if any: git refuses to open one
/// branch in two folders, so ZeusCode offers to open that folder instead.
pub fn open_elsewhere(branch: &str, worktrees: &[zeus_git::Worktree], here: &std::path::Path) -> Option<std::path::PathBuf> {
    let norm = |p: &std::path::Path| p.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_lowercase();
    worktrees.iter().find(|w| w.branch.as_deref() == Some(branch) && norm(&w.path) != norm(here)).map(|w| w.path.clone())
}

/// The folder in git's "already used by worktree at '…'" (or "already checked out at '…'").
pub fn used_by_worktree(error: &str) -> Option<String> {
    let i = error.find("used by worktree at '").map(|i| i + "used by worktree at '".len()).or_else(|| error.find("checked out at '").map(|i| i + "checked out at '".len()))?;
    let rest = &error[i..];
    rest.find('\'').map(|e| rest[..e].to_string())
}
