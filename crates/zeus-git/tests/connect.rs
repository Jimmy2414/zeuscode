use std::path::Path;

use zeus_core::testutil::TempDir;
use zeus_core::{CmdOutput, CommandRunner, FakeRunner, SystemRunner};
use zeus_git::{
    connect_state, first_push_command, in_folder, identity_command, init_command, login_command, remote_command, sh_quote, ConnectState, ConnectStep,
    RemoteChoice,
};

fn out(status: i32, stdout: &str) -> CmdOutput {
    CmdOutput { status, stdout: stdout.into(), stderr: String::new() }
}

#[test]
fn quote_handles_single_quote_and_n() {
    assert_eq!(sh_quote("O'Brien Muñoz"), r"'O'\''Brien Muñoz'");
    assert_eq!(
        identity_command("Juan Ignacio Muñoz", "a@b.c"),
        "git config --global user.name 'Juan Ignacio Muñoz' && git config --global user.email 'a@b.c'"
    );
}

#[test]
fn commands_are_exact() {
    assert_eq!(init_command(false), "git init && git add -A && git commit -m 'Primer commit'");
    assert_eq!(login_command(), "gh auth login --web --git-protocol https");
    assert_eq!(first_push_command("main"), "git push -u origin 'main'");
    assert_eq!(
        remote_command(&RemoteChoice::Existing { url: "https://github.com/x/y.git".into() }, "y"),
        "git remote add origin 'https://github.com/x/y.git' && git push -u origin HEAD"
    );
}

#[test]
fn remote_command_private_by_default() {
    assert_eq!(remote_command(&RemoteChoice::Create { public: false }, "zeuscode"), "gh repo create 'zeuscode' --private --source=. --push");
    assert_eq!(remote_command(&RemoteChoice::Create { public: true }, "zeuscode"), "gh repo create 'zeuscode' --public --source=. --push");
}

#[test]
fn fresh_folder_needs_everything() {
    let r = FakeRunner::new();
    r.expect("git", &["rev-parse", "--is-inside-work-tree"], out(128, ""));
    r.expect("git", &["config", "user.name"], out(1, ""));
    r.expect("git", &["config", "user.email"], out(1, ""));
    // no expectation for `gh`: the fake answers ToolMissing, like a machine without GitHub CLI
    let st = connect_state(&r, Path::new("C:/x/mi-app"));
    let ConnectState::Steps(steps) = st else { panic!("expected steps, got {st:?}") };
    assert_eq!(
        steps,
        vec![
            ConnectStep::Identity { name: String::new(), email: String::new() },
            ConnectStep::Init,
            ConnectStep::Login { gh_installed: false },
            ConnectStep::Remote { suggested_name: "mi-app".into() },
            ConnectStep::FirstPush { branch: "main".into() },
        ]
    );
}

#[test]
fn login_without_gh() {
    let r = FakeRunner::new();
    r.expect("git", &["rev-parse", "--is-inside-work-tree"], out(0, "true\n"));
    r.expect("git", &["config", "user.name"], out(0, "Juan\n"));
    r.expect("git", &["config", "user.email"], out(0, "j@x.com\n"));
    r.expect("git", &["remote", "get-url", "origin"], out(0, "https://github.com/x/y.git\n"));
    r.expect("git", &["branch", "--show-current"], out(0, "main\n"));
    r.expect("git", &["rev-parse", "--abbrev-ref"], out(128, ""));
    let ConnectState::Steps(steps) = connect_state(&r, Path::new("C:/x/y")) else { panic!() };
    assert_eq!(steps, vec![ConnectStep::Login { gh_installed: false }, ConnectStep::FirstPush { branch: "main".into() }]);
}

#[test]
fn linked_repo_is_connected() {
    let r = FakeRunner::new();
    r.expect("git", &["rev-parse", "--is-inside-work-tree"], out(0, "true\n"));
    r.expect("git", &["config", "user.name"], out(0, "Juan\n"));
    r.expect("git", &["config", "user.email"], out(0, "j@x.com\n"));
    r.expect("gh", &["auth", "status"], out(0, ""));
    r.expect("git", &["remote", "get-url", "origin"], out(0, "https://github.com/x/y.git\n"));
    r.expect("git", &["branch", "--show-current"], out(0, "main\n"));
    r.expect("git", &["rev-parse", "--abbrev-ref"], out(0, "origin/main\n"));
    assert_eq!(connect_state(&r, Path::new("C:/x/y")), ConnectState::Connected { url: "https://github.com/x/y.git".into() });
}

fn git(dir: &Path, args: &[&str]) {
    let a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    assert_eq!(SystemRunner::default().run("git", &a, Some(dir)).unwrap().status, 0, "git {args:?}");
}

#[test]
fn real_repo_without_origin_needs_remote() {
    let t = TempDir::new("connect-real");
    let d = t.path();
    git(d, &["init", "-q", "-b", "main"]);
    git(d, &["config", "user.name", "Test"]);
    git(d, &["config", "user.email", "t@t.t"]);
    std::fs::write(d.join("a.txt"), "hola").unwrap();
    git(d, &["add", "-A"]);
    git(d, &["commit", "-q", "-m", "uno"]);
    let ConnectState::Steps(steps) = connect_state(&SystemRunner::default(), d) else { panic!() };
    assert!(steps.iter().any(|s| matches!(s, ConnectStep::Remote { .. })), "{steps:?}");
    assert!(steps.iter().any(|s| matches!(s, ConnectStep::FirstPush { branch } if branch == "main")), "{steps:?}");
    assert!(!steps.iter().any(|s| matches!(s, ConnectStep::Init | ConnectStep::Identity { .. })), "{steps:?}");
}

#[test]
fn linked_and_pushed_without_gh_is_connected() {
    // origin + upstream exist: Git Credential Manager already did the login, gh is not needed
    let r = FakeRunner::new();
    r.expect("git", &["rev-parse", "--is-inside-work-tree"], out(0, "true\n"));
    r.expect("git", &["config", "user.name"], out(0, "Juan\n"));
    r.expect("git", &["config", "user.email"], out(0, "j@x.com\n"));
    r.expect("git", &["remote", "get-url", "origin"], out(0, "https://github.com/x/y.git\n"));
    r.expect("git", &["branch", "--show-current"], out(0, "main\n"));
    r.expect("git", &["rev-parse", "--abbrev-ref"], out(0, "origin/main\n"));
    assert_eq!(connect_state(&r, Path::new("C:/x/y")), ConnectState::Connected { url: "https://github.com/x/y.git".into() });
}

#[test]
fn commands_run_in_the_project_folder() {
    assert_eq!(in_folder(Path::new(r"C:\Users\Juan Muñoz\mi app"), "git init"), "cd 'C:/Users/Juan Muñoz/mi app' && git init");
}

#[test]
fn empty_init_creates_readme() {
    assert!(init_command(true).starts_with("printf '# %s\\n' \"$(basename \"$PWD\")\" > README.md && git init"), "{}", init_command(true));
    let t = zeus_core::testutil::TempDir::new("empty-init");
    std::fs::create_dir_all(t.path().join(".git")).unwrap();
    assert!(zeus_git::folder_is_empty(t.path()));
    std::fs::write(t.path().join("x.ino"), "").unwrap();
    assert!(!zeus_git::folder_is_empty(t.path()));
}
