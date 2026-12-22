use std::path::Path;
use zeus_core::{CmdOutput, CommandRunner, ToolError};

use crate::{apply_name_status, explain, parse_diff, parse_log, parse_numstat, parse_status_v2, Commit, CommitDetail, DiffLine, GitProblem, RepoStatus};

/// Git never waits for a password on a hidden stdin, and speaks English so `explain` can read it.
pub const GIT_ENV: [(&str, &str); 2] = [("GIT_TERMINAL_PROMPT", "0"), ("LC_ALL", "C")];

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error(transparent)]
    Tool(#[from] ToolError),
    #[error("git needs your name and email before the first commit")]
    IdentityMissing,
    #[error("git: {0:?}")]
    Problem(GitProblem, String),
    #[error("empty commit message")]
    EmptyMessage,
    #[error("invalid branch name")]
    BadBranchName,
    #[error("git failed: {0}")]
    Failed(String),
}

impl GitError {
    /// Text for the user, in their language.
    pub fn message(&self, lang: zeus_core::Lang) -> String {
        match self {
            GitError::Tool(e) => e.message(lang),
            GitError::IdentityMissing => zeus_core::t(lang, "git.identity"),
            GitError::Problem(p, _) => zeus_core::t(lang, p.key()),
            GitError::EmptyMessage => zeus_core::t(lang, "git.empty_message"),
            GitError::BadBranchName => zeus_core::t(lang, "git.bad_branch"),
            GitError::Failed(d) => zeus_core::tf(lang, "git.failed", &[("detail", d)]),
        }
    }
}

fn git(runner: &dyn CommandRunner, dir: &Path, args: &[&str]) -> Result<CmdOutput, GitError> {
    let a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    Ok(runner.run_env("git", &a, Some(dir), &GIT_ENV)?)
}

fn git_ok(runner: &dyn CommandRunner, dir: &Path, args: &[&str]) -> Result<CmdOutput, GitError> {
    let out = git(runner, dir, args)?;
    if out.status != 0 {
        return Err(failure(&out));
    }
    Ok(out)
}

fn failure(out: &CmdOutput) -> GitError {
    let text = format!("{}\n{}", out.stderr.trim(), out.stdout.trim()).trim().to_string();
    match explain(&text) {
        Some(p) => GitError::Problem(p, text),
        None => GitError::Failed(out.stderr.trim().to_string()),
    }
}

fn has_head(runner: &dyn CommandRunner, dir: &Path) -> Result<bool, GitError> {
    Ok(git(runner, dir, &["rev-parse", "--verify", "-q", "HEAD"])?.status == 0)
}

pub fn is_repo(runner: &dyn CommandRunner, dir: &Path) -> bool {
    git(runner, dir, &["rev-parse", "--is-inside-work-tree"])
        .map(|o| o.status == 0 && o.stdout.trim() == "true")
        .unwrap_or(false)
}

fn has_identity(runner: &dyn CommandRunner, dir: &Path) -> Result<bool, GitError> {
    for key in ["user.name", "user.email"] {
        let o = git(runner, dir, &["config", key])?;
        if o.status != 0 || o.stdout.trim().is_empty() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Keeps ZeusCode's build folder out of the repo without touching the user's .gitignore.
fn exclude_build_output(dir: &Path) -> Result<(), GitError> {
    let exclude = dir.join(".git").join("info").join("exclude");
    let current = std::fs::read_to_string(&exclude).unwrap_or_default();
    if current.lines().any(|l| l.trim() == ".zeuscode/build/") {
        return Ok(());
    }
    std::fs::create_dir_all(exclude.parent().unwrap()).map_err(|e| GitError::Failed(e.to_string()))?;
    let sep = if current.is_empty() || current.ends_with('\n') { "" } else { "\n" };
    std::fs::write(&exclude, format!("{current}{sep}.zeuscode/build/\n")).map_err(|e| GitError::Failed(e.to_string()))
}

/// "Activar historial": `git init` + first commit with everything in the folder.
pub fn activate_history(runner: &dyn CommandRunner, dir: &Path) -> Result<(), GitError> {
    if !has_identity(runner, dir)? {
        return Err(GitError::IdentityMissing);
    }
    git_ok(runner, dir, &["init"])?;
    exclude_build_output(dir)?;
    git_ok(runner, dir, &["add", "-A"])?;
    git_ok(runner, dir, &["commit", "-m", "Inicio del historial (ZeusCode)"])?;
    Ok(())
}

pub fn status(runner: &dyn CommandRunner, dir: &Path) -> Result<RepoStatus, GitError> {
    let out = git_ok(runner, dir, &["-c", "core.quotePath=false", "status", "--porcelain=v2", "--branch", "-z"])?;
    Ok(parse_status_v2(&out.stdout))
}

pub fn stage(runner: &dyn CommandRunner, dir: &Path, paths: &[String]) -> Result<(), GitError> {
    let mut args = vec!["add", "--"];
    args.extend(paths.iter().map(String::as_str));
    git_ok(runner, dir, &args).map(|_| ())
}

pub fn commit(runner: &dyn CommandRunner, dir: &Path, msg: &str) -> Result<(), GitError> {
    if msg.trim().is_empty() {
        return Err(GitError::EmptyMessage);
    }
    git_ok(runner, dir, &["commit", "-m", msg]).map(|_| ())
}

/// Pushes; a branch that was never pushed goes to `origin` with `-u`.
pub fn push(runner: &dyn CommandRunner, dir: &Path) -> Result<(), GitError> {
    git_ok(runner, dir, &push_args(runner, dir)?.iter().map(String::as_str).collect::<Vec<_>>()).map(|_| ())
}

/// The arguments `push` would use, so the UI can run them as a cancellable process.
pub fn push_args(runner: &dyn CommandRunner, dir: &Path) -> Result<Vec<String>, GitError> {
    let st = status(runner, dir)?;
    match (&st.upstream, &st.branch) {
        (None, Some(branch)) => {
            let remotes = git_ok(runner, dir, &["remote"])?.stdout;
            if remotes.lines().any(|r| r.trim() == "origin") {
                Ok(vec!["push".into(), "-u".into(), "origin".into(), branch.clone()])
            } else {
                Err(GitError::Problem(GitProblem::NoUpstream, String::new()))
            }
        }
        _ => Ok(vec!["push".into()]),
    }
}

/// Error for a finished `git` process run outside `CommandRunner` (cancellable push/pull).
pub fn error_for(out: &CmdOutput) -> Option<GitError> {
    (out.status != 0).then(|| failure(out))
}

pub fn unstage(runner: &dyn CommandRunner, dir: &Path, paths: &[String]) -> Result<(), GitError> {
    let mut args = if has_head(runner, dir)? { vec!["restore", "--staged", "--"] } else { vec!["rm", "--cached", "-q", "--"] };
    args.extend(paths.iter().map(String::as_str));
    git_ok(runner, dir, &args).map(|_| ())
}

/// Lines changed in one file: staged (index vs HEAD) or not (worktree vs index). Untracked files
/// show as entirely added.
pub fn diff(runner: &dyn CommandRunner, dir: &Path, path: &str, staged: bool) -> Result<Vec<DiffLine>, GitError> {
    let q = ["-c", "core.quotePath=false"];
    let tracked = git(runner, dir, &["ls-files", "--error-unmatch", "--", path])?.status == 0;
    let out = if staged {
        git_ok(runner, dir, &[&q[..], &["diff", "--cached", "--", path]].concat())?
    } else if tracked {
        git_ok(runner, dir, &[&q[..], &["diff", "--", path]].concat())?
    } else {
        // --no-index exits with 1 when the files differ.
        let out = git(runner, dir, &[&q[..], &["diff", "--no-index", "--", "/dev/null", path]].concat())?;
        if out.status > 1 {
            return Err(failure(&out));
        }
        out
    };
    Ok(parse_diff(&out.stdout))
}

/// Last `n` commits, newest first; a repo without commits has none.
pub fn log(runner: &dyn CommandRunner, dir: &Path, n: u32) -> Result<Vec<Commit>, GitError> {
    if !has_head(runner, dir)? {
        return Ok(Vec::new());
    }
    let n = n.to_string();
    let out = git_ok(runner, dir, &["log", "--format=%h%x1f%an%x1f%at%x1f%s%x1e", "-n", &n])?;
    Ok(parse_log(&out.stdout))
}

/// Saves name and email in the user's global git config.
pub fn set_identity(runner: &dyn CommandRunner, dir: &Path, name: &str, email: &str) -> Result<(), GitError> {
    git_ok(runner, dir, &["config", "--global", "user.name", name])?;
    git_ok(runner, dir, &["config", "--global", "user.email", email]).map(|_| ())
}

pub fn pull(runner: &dyn CommandRunner, dir: &Path) -> Result<(), GitError> {
    git_ok(runner, dir, &["pull", "--ff-only"]).map(|_| ())
}

/// Message, author, date and changed files of one commit (the root commit too).
pub fn commit_detail(runner: &dyn CommandRunner, dir: &Path, hash: &str) -> Result<CommitDetail, GitError> {
    let q = ["-c", "core.quotePath=false"];
    let head = git_ok(runner, dir, &[&q[..], &["show", "-s", "--format=%h%x1f%an%x1f%at%x1f%B", hash]].concat())?.stdout;
    let mut f = head.splitn(4, '\x1f');
    let short = f.next().unwrap_or(hash).trim().to_string();
    let author = f.next().unwrap_or("").to_string();
    let when = f.next().unwrap_or("").to_string();
    let message = f.next().unwrap_or("").trim().to_string();
    let numstat = git_ok(runner, dir, &[&q[..], &["show", "-m", "--first-parent", "--format=", "--numstat", "-z", "-M", "--root", hash]].concat())?.stdout;
    let names = git_ok(runner, dir, &[&q[..], &["show", "-m", "--first-parent", "--format=", "--name-status", "-z", "-M", "--root", hash]].concat())?.stdout;
    let mut files = parse_numstat(&numstat);
    apply_name_status(&mut files, &names);
    Ok(CommitDetail { hash: short, author, when, message, files })
}

/// The lines one commit changed in one file.
/// Merge commits diff against their first parent; a rename passes both paths so git pairs them.
pub fn commit_file_diff(runner: &dyn CommandRunner, dir: &Path, hash: &str, file: &crate::CommitFile) -> Result<Vec<DiffLine>, GitError> {
    let mut args = vec!["-c", "core.quotePath=false", "show", "-m", "--first-parent", "--format=", "-M", "--root", hash, "--"];
    if let Some(old) = file.old_path.as_deref() {
        args.push(old);
    }
    args.push(&file.path);
    let out = git_ok(runner, dir, &args)?;
    Ok(parse_diff(&out.stdout))
}

/// The local branches and the one checked out (`None` when HEAD is detached).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Branches {
    pub current: Option<String>,
    pub local: Vec<String>,
}

/// Output of `git branch --format=%(refname:short)%09%(HEAD)`: one "name<TAB>*" per line; sorted.
pub fn parse_branches(out: &str) -> Branches {
    let mut b = Branches::default();
    for line in out.lines() {
        let line = line.trim_end_matches('\r');
        let (name, head) = line.split_once('\t').unwrap_or((line, ""));
        let name = name.trim();
        // "(HEAD detached at …)" is not a branch.
        if name.is_empty() || name.starts_with('(') {
            continue;
        }
        if head.trim() == "*" {
            b.current = Some(name.to_string());
        }
        b.local.push(name.to_string());
    }
    b.local.sort();
    b
}

/// A conservative subset of git's rules (`git check-ref-format`): no spaces or control characters,
/// none of `~^:?*[\`, no `..`, `@{` or `//`, not starting with `-` or `/`, not ending in `/`, `.` or `.lock`.
pub fn valid_branch_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['-', '/', '.'])
        && !name.ends_with(['/', '.'])
        && !name.ends_with(".lock")
        && !name.contains("..")
        && !name.contains("@{")
        && !name.contains("//")
        && !name.chars().any(|c| c.is_whitespace() || c.is_control() || "~^:?*[\\".contains(c))
}

pub fn branches(runner: &dyn CommandRunner, dir: &Path) -> Result<Branches, GitError> {
    let out = git_ok(runner, dir, &["branch", "--format=%(refname:short)%09%(HEAD)"])?;
    Ok(parse_branches(&out.stdout))
}

/// `git switch <name>`; git refuses (and says why) when local changes would be lost.
pub fn switch_branch(runner: &dyn CommandRunner, dir: &Path, name: &str) -> Result<(), GitError> {
    if !valid_branch_name(name) {
        return Err(GitError::BadBranchName);
    }
    git_ok(runner, dir, &["switch", name]).map(|_| ())
}

/// `git switch -c <name>`: a new branch from the current one, checked out; local changes come along.
pub fn create_branch(runner: &dyn CommandRunner, dir: &Path, name: &str) -> Result<(), GitError> {
    if !valid_branch_name(name) {
        return Err(GitError::BadBranchName);
    }
    git_ok(runner, dir, &["switch", "-c", name]).map(|_| ())
}

/// A worktree of the repo, from `git worktree list --porcelain`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub path: std::path::PathBuf,
    /// `None` when its HEAD is detached.
    pub branch: Option<String>,
}

pub fn parse_worktrees(porcelain: &str) -> Vec<Worktree> {
    let mut out = Vec::new();
    let mut cur: Option<Worktree> = None;
    for line in porcelain.lines().map(|l| l.trim_end_matches('\r')) {
        if let Some(p) = line.strip_prefix("worktree ") {
            out.extend(cur.take());
            cur = Some(Worktree { path: std::path::PathBuf::from(p), branch: None });
        } else if let (Some(b), Some(w)) = (line.strip_prefix("branch "), cur.as_mut()) {
            w.branch = Some(b.strip_prefix("refs/heads/").unwrap_or(b).to_string());
        }
    }
    out.extend(cur);
    out
}

pub fn worktrees(runner: &dyn CommandRunner, root: &Path) -> Result<Vec<Worktree>, GitError> {
    Ok(parse_worktrees(&git_ok(runner, root, &["worktree", "list", "--porcelain"])?.stdout))
}

/// Files a chat's copy changed against the user's branch: committed on `branch` since the common
/// point, plus anything not committed in the copy `wt`. Sorted, without repeats.
pub fn changed_files(runner: &dyn CommandRunner, root: &Path, wt: &Path, branch: &str) -> Result<Vec<String>, GitError> {
    let range = format!("HEAD...{branch}");
    let mut files: Vec<String> = git_ok(runner, root, &["diff", "--name-only", &range])?.stdout.lines().map(|l| l.trim().to_string()).collect();
    for line in git_ok(runner, wt, &["status", "--porcelain", "-uall"])?.stdout.lines() {
        if line.len() > 3 {
            let path = &line[3..];
            // A rename shows "old -> new": the new name is the file that exists.
            files.push(path.rsplit(" -> ").next().unwrap_or(path).trim_matches('"').to_string());
        }
    }
    files.retain(|f| !f.is_empty());
    files.sort();
    files.dedup();
    Ok(files)
}

/// Commits everything pending in the copy `wt`. `false`: there was nothing to commit.
pub fn commit_all_in(runner: &dyn CommandRunner, wt: &Path, msg: &str) -> Result<bool, GitError> {
    if git_ok(runner, wt, &["status", "--porcelain"])?.stdout.trim().is_empty() {
        return Ok(false);
    }
    git_ok(runner, wt, &["add", "-A"])?;
    commit(runner, wt, msg)?;
    Ok(true)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeResult {
    Merged,
    /// The merge was undone (`git merge --abort`); these files clash.
    Conflicts(Vec<String>),
}

/// `git merge --no-ff <branch>` into the checked-out branch of `root`. With conflicts the merge is
/// aborted, so the repo is left exactly as it was.
pub fn merge_branch(runner: &dyn CommandRunner, root: &Path, branch: &str, msg: &str) -> Result<MergeResult, GitError> {
    if !valid_branch_name(branch) {
        return Err(GitError::BadBranchName);
    }
    let out = git(runner, root, &["merge", "--no-ff", "-m", msg, branch])?;
    if out.status == 0 {
        return Ok(MergeResult::Merged);
    }
    let conflicts: Vec<String> = git(runner, root, &["diff", "--name-only", "--diff-filter=U"])?
        .stdout
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    // Undo a half-done merge in every case (it is a no-op when git refused before starting).
    let _ = git(runner, root, &["merge", "--abort"]);
    if conflicts.is_empty() {
        Err(failure(&out))
    } else {
        Ok(MergeResult::Conflicts(conflicts))
    }
}

/// Like [`merge_branch`], but a merge with conflicts stays open so the user resolves it (Git →
/// conflictos); `Conflicts` lists the files.
pub fn merge_branch_open(runner: &dyn CommandRunner, root: &Path, branch: &str, msg: &str) -> Result<MergeResult, GitError> {
    if !valid_branch_name(branch) {
        return Err(GitError::BadBranchName);
    }
    let out = git(runner, root, &["merge", "--no-ff", "-m", msg, branch])?;
    if out.status == 0 {
        return Ok(MergeResult::Merged);
    }
    let conflicts = crate::unmerged(runner, root)?;
    if conflicts.is_empty() {
        let _ = git(runner, root, &["merge", "--abort"]);
        Err(failure(&out))
    } else {
        Ok(MergeResult::Conflicts(conflicts))
    }
}

/// Deletes the copy (even with uncommitted files) and its branch.
pub fn remove_worktree(runner: &dyn CommandRunner, root: &Path, wt: &Path, branch: &str) -> Result<(), GitError> {
    let wt_s = wt.to_string_lossy().to_string();
    git_ok(runner, root, &["worktree", "remove", "--force", &wt_s])?;
    if valid_branch_name(branch) {
        git_ok(runner, root, &["branch", "-D", branch])?;
    }
    Ok(())
}

/// The common commit of `HEAD` and `branch` (where the chat's copy started from Juan's branch).
pub fn merge_base(runner: &dyn CommandRunner, root: &Path, branch: &str) -> Result<String, GitError> {
    Ok(git_ok(runner, root, &["merge-base", "HEAD", branch])?.stdout.trim().to_string())
}

/// A file's text at `rev` (`None` when it did not exist there).
pub fn show_file(runner: &dyn CommandRunner, root: &Path, rev: &str, path: &str) -> Result<Option<String>, GitError> {
    let spec = format!("{rev}:{}", path.replace('\\', "/"));
    let out = git(runner, root, &["show", &spec])?;
    Ok((out.status == 0).then_some(out.stdout))
}

/// A git run with a separate index file, so the user's stage is never touched.
fn git_with_index(runner: &dyn CommandRunner, dir: &Path, index: &Path, args: &[&str]) -> Result<CmdOutput, GitError> {
    let a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let idx = index.to_string_lossy().to_string();
    let mut env: Vec<(&str, &str)> = GIT_ENV.to_vec();
    env.push(("GIT_INDEX_FILE", &idx));
    let out = runner.run_env("git", &a, Some(dir), &env)?;
    if out.status != 0 {
        return Err(failure(&out));
    }
    Ok(out)
}

fn temp_index(tag: &str) -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("zeus-{tag}-{}-{n}.index", std::process::id()))
}

/// A snapshot of every non-ignored file as it is now (pending changes and untracked files too), as
/// a commit kept under `refs/zeus/checkpoints/`. The user's branch, HEAD and stage do not change.
pub fn checkpoint(runner: &dyn CommandRunner, dir: &Path) -> Result<String, GitError> {
    let index = temp_index("cp");
    let result = (|| {
        git_with_index(runner, dir, &index, &["add", "-A"])?;
        let tree = git_with_index(runner, dir, &index, &["write-tree"])?.stdout.trim().to_string();
        let mut args = vec!["commit-tree", tree.as_str(), "-m", "ZeusCode checkpoint"];
        let head = git(runner, dir, &["rev-parse", "--verify", "-q", "HEAD"])?;
        let head = head.stdout.trim().to_string();
        if !head.is_empty() {
            args.extend(["-p", head.as_str()]);
        }
        let commit = git_ok(runner, dir, &args)?.stdout.trim().to_string();
        let r = format!("refs/zeus/checkpoints/{commit}");
        git_ok(runner, dir, &["update-ref", &r, &commit])?;
        Ok(commit)
    })();
    let _ = std::fs::remove_file(&index);
    result
}

/// Puts every non-ignored file back as it was at `commit` (from [`checkpoint`]): changed files
/// return, deleted ones come back, files created after it are removed. Ignored files (node_modules,
/// .env…) and the stage are not touched.
pub fn restore_checkpoint(runner: &dyn CommandRunner, dir: &Path, commit: &str) -> Result<(), GitError> {
    let in_cp: std::collections::HashSet<String> =
        git_ok(runner, dir, &["ls-tree", "-r", "--name-only", commit])?.stdout.lines().map(str::to_string).collect();
    let now = git_ok(runner, dir, &["ls-files", "--cached", "--others", "--exclude-standard"])?;
    for f in now.stdout.lines().filter(|f| !in_cp.contains(*f)) {
        let p = dir.join(f);
        if p.is_file() {
            let _ = std::fs::remove_file(p);
        }
    }
    git_ok(runner, dir, &["restore", &format!("--source={commit}"), "--worktree", "--", "."]).map(|_| ())
}

/// `git switch -c <name> <base>`: a new branch born from `base` (local or `origin/…`), checked out.
pub fn create_branch_from(runner: &dyn CommandRunner, dir: &Path, name: &str, base: &str) -> Result<(), GitError> {
    if !valid_branch_name(name) {
        return Err(GitError::BadBranchName);
    }
    git_ok(runner, dir, &["switch", "-c", name, base]).map(|_| ())
}

/// Remote branches (`origin/develop`…), without `origin/HEAD`.
pub fn remote_branches(runner: &dyn CommandRunner, dir: &Path) -> Result<Vec<String>, GitError> {
    let out = git_ok(runner, dir, &["branch", "-r", "--format=%(refname:short)"])?;
    Ok(out.stdout.lines().map(str::trim).filter(|l| !l.is_empty() && !l.ends_with("/HEAD") && l.contains('/')).map(str::to_string).collect())
}

/// `git fetch --prune`: brings the remote's new branches (and forgets the deleted ones).
pub fn fetch(runner: &dyn CommandRunner, dir: &Path) -> Result<(), GitError> {
    git_ok(runner, dir, &["fetch", "--prune"]).map(|_| ())
}
