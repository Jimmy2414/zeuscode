/// Git failures ZeusCode can explain in plain words. Git runs with `LC_ALL=C`, so stderr is English.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitProblem {
    NotARepo,
    NoUpstream,
    AuthFailed,
    Offline,
    NothingToCommit,
    NeedsIdentity,
    PullConflict,
    Rejected,
}

impl GitProblem {
    /// Locale key for the user-facing text.
    pub fn key(self) -> &'static str {
        match self {
            GitProblem::NotARepo => "git.problem.not_a_repo",
            GitProblem::NoUpstream => "git.problem.no_upstream",
            GitProblem::AuthFailed => "git.problem.auth",
            GitProblem::Offline => "git.problem.offline",
            GitProblem::NothingToCommit => "git.problem.nothing",
            GitProblem::NeedsIdentity => "git.problem.identity",
            GitProblem::PullConflict => "git.problem.pull_conflict",
            GitProblem::Rejected => "git.problem.rejected",
        }
    }
}

pub fn explain(stderr: &str) -> Option<GitProblem> {
    let s = stderr.to_ascii_lowercase();
    let has = |n: &str| s.contains(n);
    Some(if has("not a git repository") {
        GitProblem::NotARepo
    } else if has("please tell me who you are") || has("author identity unknown") {
        GitProblem::NeedsIdentity
    } else if has("does not appear to be a git repository") || has("no such remote") {
        // checked before Offline: a missing `origin` is "not linked yet", never "no connection"
        GitProblem::NoUpstream
    } else if has("has no upstream branch") || has("no configured push destination") || has("no tracking information") {
        GitProblem::NoUpstream
    } else if has("authentication failed") || has("terminal prompts disabled") || has("permission denied (publickey)") || has("could not read username") {
        GitProblem::AuthFailed
    } else if has("could not resolve host") || has("failed to connect") || has("connection timed out") || has("network is unreachable") {
        GitProblem::Offline
    } else if has("not possible to fast-forward") || has("divergent branches") || has("conflict") {
        GitProblem::PullConflict
    } else if has("[rejected]") || has("failed to push some refs") {
        GitProblem::Rejected
    } else if has("nothing to commit") || has("no changes added to commit") {
        GitProblem::NothingToCommit
    } else {
        return None;
    })
}
