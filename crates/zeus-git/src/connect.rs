//! "Conectar con GitHub": which steps are missing, and the real command for each one.
//! ZeusCode never handles tokens: login is done by `gh` or by Git Credential Manager in the visible terminal.
use std::path::Path;

use zeus_core::CommandRunner;

use crate::{is_repo, GIT_ENV};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectStep {
    Init,
    /// What is already configured (may be empty), to prefill the form.
    Identity { name: String, email: String },
    Login { gh_installed: bool },
    Remote { suggested_name: String },
    FirstPush { branch: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectState {
    Steps(Vec<ConnectStep>),
    Connected { url: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteChoice {
    Create { public: bool },
    Existing { url: String },
}

/// Trimmed stdout when the command ran and exited 0.
fn git_out(runner: &dyn CommandRunner, dir: &Path, args: &[&str]) -> Option<String> {
    let a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    runner.run_env("git", &a, Some(dir), &GIT_ENV).ok().filter(|o| o.status == 0).map(|o| o.stdout.trim().to_string())
}

/// Missing steps in the order they must run. Identity goes before Init because the first commit needs it.
pub fn connect_state(runner: &dyn CommandRunner, dir: &Path) -> ConnectState {
    let mut steps = Vec::new();
    let repo = is_repo(runner, dir);
    let name = git_out(runner, dir, &["config", "user.name"]).unwrap_or_default();
    let email = git_out(runner, dir, &["config", "user.email"]).unwrap_or_default();
    if name.is_empty() || email.is_empty() {
        steps.push(ConnectStep::Identity { name, email });
    }
    if !repo {
        steps.push(ConnectStep::Init);
    }
    let suggested_name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "mi-proyecto".into());
    let url = if repo { git_out(runner, dir, &["remote", "get-url", "origin"]).filter(|u| !u.is_empty()) } else { None };
    let branch = if repo { git_out(runner, dir, &["branch", "--show-current"]).filter(|b| !b.is_empty()) } else { None };
    let upstream = repo && git_out(runner, dir, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"]).is_some();
    // Linked and already pushed: the login worked (gh or Git Credential Manager), so it isn't a missing step.
    if !(url.is_some() && upstream) {
        match runner.run("gh", &["auth".to_string(), "status".to_string()], Some(dir)) {
            Ok(o) if o.status == 0 => {}
            Ok(_) => steps.push(ConnectStep::Login { gh_installed: true }),
            Err(_) => steps.push(ConnectStep::Login { gh_installed: false }),
        }
    }
    if url.is_none() {
        steps.push(ConnectStep::Remote { suggested_name });
    }
    if !upstream {
        steps.push(ConnectStep::FirstPush { branch: branch.unwrap_or_else(|| "main".into()) });
    }
    match (steps.is_empty(), url) {
        (true, Some(url)) => ConnectState::Connected { url },
        _ => ConnectState::Steps(steps),
    }
}

/// Runs `cmd` from the project folder, whatever folder the terminal is in (Git Bash takes `C:/…` paths).
pub fn in_folder(root: &Path, cmd: &str) -> String {
    format!("cd {} && {cmd}", sh_quote(&root.to_string_lossy().replace('\\', "/")))
}

/// Bash single quotes; each `'` becomes `'\''`.
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// `empty`: the folder has no files, so a README is written first (a commit needs something).
pub fn init_command(empty: bool) -> String {
    let base = "git init && git add -A && git commit -m 'Primer commit'";
    if empty {
        format!("printf '# %s\\n' \"$(basename \"$PWD\")\" > README.md && {base}")
    } else {
        base.to_string()
    }
}

/// True when the folder has nothing but (maybe) `.git`.
pub fn folder_is_empty(dir: &std::path::Path) -> bool {
    std::fs::read_dir(dir).map(|rd| rd.flatten().all(|e| e.file_name() == ".git")).unwrap_or(true)
}

pub fn identity_command(name: &str, email: &str) -> String {
    format!("git config --global user.name {} && git config --global user.email {}", sh_quote(name), sh_quote(email))
}

pub fn login_command() -> &'static str {
    "gh auth login --web --git-protocol https"
}

pub fn remote_command(choice: &RemoteChoice, name: &str) -> String {
    match choice {
        RemoteChoice::Create { public } => {
            let vis = if *public { "--public" } else { "--private" };
            format!("gh repo create {} {vis} --source=. --push", sh_quote(name))
        }
        RemoteChoice::Existing { url } => format!("git remote add origin {} && git push -u origin HEAD", sh_quote(url)),
    }
}

pub fn first_push_command(branch: &str) -> String {
    format!("git push -u origin {}", sh_quote(branch))
}
