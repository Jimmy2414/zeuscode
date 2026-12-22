//! Bringing the remote's work in: see what comes before touching anything, join it (merge or
//! rebase, with local changes stashed aside) and finish or undo a join that stopped on conflicts.

use std::path::Path;
use zeus_core::{CmdOutput, CommandRunner};

use crate::{apply_name_status, parse_log, parse_numstat, Commit, CommitFile, GitError, GIT_ENV};

/// What `git fetch` brought that the checked-out branch does not have yet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Incoming {
    /// e.g. `origin/main`.
    pub upstream: String,
    /// Newest first.
    pub commits: Vec<Commit>,
    /// Files the incoming commits change (since the common point), with +/−.
    pub files: Vec<CommitFile>,
}

/// How to join two histories that went apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    /// A merge commit; nothing is rewritten (the default).
    Merge,
    /// The local commits go on top of the incoming ones.
    Rebase,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncResult {
    Done,
    /// The join stopped: these files have conflicts to resolve (the repo is left mid-join).
    Conflicts(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeKind {
    Merge,
    Rebase,
}

/// A join that is waiting for the user (after conflicts), maybe from an earlier session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeState {
    pub kind: MergeKind,
    /// Files still with conflicts (unmerged in the index).
    pub conflicts: Vec<String>,
}

/// Which side of a conflict to keep for a whole file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Git's "ours" (stage 2).
    Ours,
    /// Git's "theirs" (stage 3).
    Theirs,
}

/// Git never opens an editor here: the merge message stays the one git proposes.
const NO_EDITOR: [(&str, &str); 4] = [("GIT_TERMINAL_PROMPT", "0"), ("LC_ALL", "C"), ("GIT_EDITOR", "true"), ("GIT_SEQUENCE_EDITOR", "true")];

fn run(runner: &dyn CommandRunner, dir: &Path, args: &[&str]) -> Result<CmdOutput, GitError> {
    let a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    Ok(runner.run_env("git", &a, Some(dir), &NO_EDITOR)?)
}

fn run_ok(runner: &dyn CommandRunner, dir: &Path, args: &[&str]) -> Result<CmdOutput, GitError> {
    let out = run(runner, dir, args)?;
    match crate::error_for(&out) {
        Some(e) => Err(e),
        None => Ok(out),
    }
}

/// The branch's upstream (`origin/main`), or `None` when it has none.
pub fn upstream(runner: &dyn CommandRunner, dir: &Path) -> Result<Option<String>, GitError> {
    let a: Vec<String> = ["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"].iter().map(|s| s.to_string()).collect();
    let out = runner.run_env("git", &a, Some(dir), &GIT_ENV)?;
    Ok((out.status == 0).then(|| out.stdout.trim().to_string()).filter(|s| !s.is_empty()))
}

/// What comes from the upstream (as of the last fetch). `None` without an upstream.
pub fn incoming(runner: &dyn CommandRunner, dir: &Path) -> Result<Option<Incoming>, GitError> {
    let Some(up) = upstream(runner, dir)? else { return Ok(None) };
    let q = ["-c", "core.quotePath=false"];
    let log = run_ok(runner, dir, &[&q[..], &["log", "--format=%h%x1f%an%x1f%at%x1f%s%x1e", "HEAD..@{u}"]].concat())?;
    let commits = parse_log(&log.stdout);
    if commits.is_empty() {
        return Ok(Some(Incoming { upstream: up, commits, files: Vec::new() }));
    }
    let numstat = run_ok(runner, dir, &[&q[..], &["diff", "--numstat", "-z", "-M", "HEAD...@{u}"]].concat())?;
    let names = run_ok(runner, dir, &[&q[..], &["diff", "--name-status", "-z", "-M", "HEAD...@{u}"]].concat())?;
    let mut files = parse_numstat(&numstat.stdout);
    apply_name_status(&mut files, &names.stdout);
    Ok(Some(Incoming { upstream: up, commits, files }))
}

/// The conflicted paths listed by `git merge-tree --write-tree --name-only`: the first line is
/// the tree; then one path per line until a blank line.
pub fn parse_merge_tree(out: &str) -> Vec<String> {
    let mut v: Vec<String> = out.lines().skip(1).map(|l| l.trim_end_matches('\r')).take_while(|l| !l.is_empty()).map(str::to_string).collect();
    v.dedup();
    v
}

/// Files a merge with the upstream would leave in conflict, worked out without touching the
/// folder or the stage. Only committed work counts. `None` when git cannot tell (no upstream, an
/// old git).
pub fn predict_conflicts(runner: &dyn CommandRunner, dir: &Path) -> Option<Vec<String>> {
    upstream(runner, dir).ok().flatten()?;
    let out = run(runner, dir, &["-c", "core.quotePath=false", "merge-tree", "--write-tree", "--name-only", "--no-messages", "HEAD", "@{u}"]).ok()?;
    match out.status {
        0 => Some(Vec::new()),
        1 => Some(parse_merge_tree(&out.stdout)),
        _ => None,
    }
}

/// Files with conflicts right now (unmerged in the index).
pub fn unmerged(runner: &dyn CommandRunner, dir: &Path) -> Result<Vec<String>, GitError> {
    let out = run(runner, dir, &["-c", "core.quotePath=false", "diff", "--name-only", "--diff-filter=U"])?;
    let mut v: Vec<String> = out.stdout.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    v.dedup();
    Ok(v)
}

/// Joins the upstream into the checked-out branch (already fetched). Local changes not yet
/// committed are put aside first and come back at the end (`--autostash`), so they are never lost.
/// Fast-forwards when the branch has nothing of its own.
pub fn integrate(runner: &dyn CommandRunner, dir: &Path, strategy: Strategy) -> Result<SyncResult, GitError> {
    let out = match strategy {
        Strategy::Merge => run(runner, dir, &["merge", "--autostash", "--no-edit", "@{u}"])?,
        Strategy::Rebase => run(runner, dir, &["rebase", "--autostash", "@{u}"])?,
    };
    if out.status == 0 {
        return Ok(SyncResult::Done);
    }
    let conflicts = unmerged(runner, dir)?;
    if conflicts.is_empty() {
        Err(crate::error_for(&out).unwrap_or_else(|| GitError::Failed(out.stderr.trim().to_string())))
    } else {
        Ok(SyncResult::Conflicts(conflicts))
    }
}

fn git_path_exists(runner: &dyn CommandRunner, dir: &Path, name: &str) -> Result<bool, GitError> {
    let out = run_ok(runner, dir, &["rev-parse", "--git-path", name])?;
    let p = Path::new(out.stdout.trim());
    let p = if p.is_absolute() { p.to_path_buf() } else { dir.join(p) };
    Ok(p.exists())
}

/// A merge or rebase left half done (here or in an earlier session), with its conflicts.
pub fn merge_state(runner: &dyn CommandRunner, dir: &Path) -> Result<Option<MergeState>, GitError> {
    let kind = if git_path_exists(runner, dir, "rebase-merge")? || git_path_exists(runner, dir, "rebase-apply")? {
        MergeKind::Rebase
    } else if git_path_exists(runner, dir, "MERGE_HEAD")? {
        MergeKind::Merge
    } else {
        return Ok(None);
    };
    Ok(Some(MergeState { kind, conflicts: unmerged(runner, dir)? }))
}

/// "Cancelar unión": everything goes back to how it was before (stashed changes come back too).
pub fn abort_merge(runner: &dyn CommandRunner, dir: &Path, kind: MergeKind) -> Result<(), GitError> {
    let args: &[&str] = match kind {
        MergeKind::Merge => &["merge", "--abort"],
        MergeKind::Rebase => &["rebase", "--abort"],
    };
    run_ok(runner, dir, args).map(|_| ())
}

/// "Terminar unión": every conflict is resolved, so the merge commit is made (or the rebase goes
/// on; a later commit of the rebase may stop with new conflicts).
pub fn finish_merge(runner: &dyn CommandRunner, dir: &Path, kind: MergeKind) -> Result<SyncResult, GitError> {
    let left = unmerged(runner, dir)?;
    if !left.is_empty() {
        return Ok(SyncResult::Conflicts(left));
    }
    let out = match kind {
        MergeKind::Merge => run(runner, dir, &["commit", "--no-edit"])?,
        MergeKind::Rebase => run(runner, dir, &["rebase", "--continue"])?,
    };
    if out.status == 0 {
        return Ok(SyncResult::Done);
    }
    let conflicts = unmerged(runner, dir)?;
    if !conflicts.is_empty() {
        return Ok(SyncResult::Conflicts(conflicts));
    }
    // A rebase step that became empty after resolving: skip it and go on.
    let text = format!("{}{}", out.stdout, out.stderr).to_ascii_lowercase();
    if kind == MergeKind::Rebase && (text.contains("nothing to commit") || text.contains("git rebase --skip") || text.contains("is now empty")) {
        let skip = run(runner, dir, &["rebase", "--skip"])?;
        if skip.status == 0 {
            return Ok(SyncResult::Done);
        }
        let conflicts = unmerged(runner, dir)?;
        if !conflicts.is_empty() {
            return Ok(SyncResult::Conflicts(conflicts));
        }
        return Err(crate::error_for(&skip).unwrap_or_else(|| GitError::Failed(skip.stderr.trim().to_string())));
    }
    Err(crate::error_for(&out).unwrap_or_else(|| GitError::Failed(out.stderr.trim().to_string())))
}

/// Marks a file as resolved (`git add`); a file the user deleted is marked as deleted.
pub fn mark_resolved(runner: &dyn CommandRunner, dir: &Path, path: &str) -> Result<(), GitError> {
    if dir.join(path).exists() {
        run_ok(runner, dir, &["add", "--", path]).map(|_| ())
    } else {
        run_ok(runner, dir, &["rm", "-q", "--cached", "--ignore-unmatch", "--", path]).map(|_| ())
    }
}

/// The sides of a conflicted file that exist: (`ours`, `theirs`). A side that is missing means
/// that side deleted the file.
pub fn conflict_sides(runner: &dyn CommandRunner, dir: &Path, path: &str) -> Result<(bool, bool), GitError> {
    let out = run_ok(runner, dir, &["ls-files", "-u", "--", path])?;
    let stage = |n: &str| out.stdout.lines().any(|l| l.split('\t').next().and_then(|meta| meta.split_whitespace().nth(2)) == Some(n));
    Ok((stage("2"), stage("3")))
}

/// Keeps one whole side of a conflicted file (binaries, or "todo el archivo"); when that side
/// deleted the file, it is deleted. Then the file is marked as resolved.
pub fn take_side(runner: &dyn CommandRunner, dir: &Path, path: &str, side: Side) -> Result<(), GitError> {
    let (ours, theirs) = conflict_sides(runner, dir, path)?;
    let exists = match side {
        Side::Ours => ours,
        Side::Theirs => theirs,
    };
    if exists {
        let flag = if side == Side::Ours { "--ours" } else { "--theirs" };
        run_ok(runner, dir, &["checkout", flag, "--", path])?;
        run_ok(runner, dir, &["add", "--", path]).map(|_| ())
    } else {
        run_ok(runner, dir, &["rm", "-q", "--", path]).map(|_| ())
    }
}

/// What the incoming commits change in one file (since the common point), for "ver qué viene".
pub fn incoming_file_diff(runner: &dyn CommandRunner, dir: &Path, path: &str) -> Result<Vec<crate::DiffLine>, GitError> {
    let out = run_ok(runner, dir, &["-c", "core.quotePath=false", "diff", "-M", "HEAD...@{u}", "--", path])?;
    Ok(crate::parse_diff(&out.stdout))
}
