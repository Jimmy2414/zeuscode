use zeus_core::testutil::TempDir;
use zeus_core::{CommandRunner, SystemRunner};
use zeus_git::{activate_history, branches, create_branch, parse_branches, switch_branch, valid_branch_name, GitError};

#[test]
fn parses_branch_list_with_current() {
    let b = parse_branches("main\t \nfeat/checkout\t*\r\nfix-map\t \n");
    assert_eq!(b.current.as_deref(), Some("feat/checkout"));
    assert_eq!(b.local, vec!["feat/checkout", "fix-map", "main"]);
}

#[test]
fn detached_head_has_no_current() {
    let b = parse_branches("(HEAD detached at abc123)\t*\nmain\t \n");
    assert_eq!(b.current, None);
    assert_eq!(b.local, vec!["main"]);
}

#[test]
fn branch_names_are_checked() {
    assert!(valid_branch_name("feat/zoom"));
    assert!(valid_branch_name("fix-123"));
    assert!(!valid_branch_name(""));
    assert!(!valid_branch_name("con espacio"));
    assert!(!valid_branch_name("-empieza"));
    assert!(!valid_branch_name("a..b"));
    assert!(!valid_branch_name("termina/"));
    assert!(!valid_branch_name("x.lock"));
    assert!(!valid_branch_name("a~b"));
}

#[test]
fn real_repo_create_and_switch() {
    identity();
    let r = SystemRunner::default();
    let t = TempDir::new("ramas");
    std::fs::write(t.path().join("a.ino"), "void setup(){}\n").unwrap();
    activate_history(&r, t.path()).unwrap();
    let start = branches(&r, t.path()).unwrap().current.unwrap();
    create_branch(&r, t.path(), "feat/zoom").unwrap();
    assert_eq!(branches(&r, t.path()).unwrap().current.as_deref(), Some("feat/zoom"));
    switch_branch(&r, t.path(), &start).unwrap();
    let b = branches(&r, t.path()).unwrap();
    assert_eq!(b.current.as_deref(), Some(start.as_str()));
    assert!(b.local.contains(&"feat/zoom".to_string()));
    assert!(matches!(create_branch(&r, t.path(), "mal nombre"), Err(GitError::BadBranchName)));
    let _ = r.run("git", &["status".to_string()], Some(t.path()));
}

#[test]
fn branch_from_a_chosen_base() {
    identity();
    let r = SystemRunner::default();
    let t = TempDir::new("ramas-base");
    std::fs::write(t.path().join("a.txt"), "uno\n").unwrap();
    activate_history(&r, t.path()).unwrap();
    create_branch(&r, t.path(), "develop").unwrap();
    std::fs::write(t.path().join("b.txt"), "en develop\n").unwrap();
    let _ = r.run("git", &["add".into(), ".".into()], Some(t.path()));
    let _ = r.run("git", &["commit".into(), "-m".into(), "d".into()], Some(t.path()));
    switch_branch(&r, t.path(), "main").unwrap();
    zeus_git::create_branch_from(&r, t.path(), "fix/abc-1", "develop").unwrap();
    assert_eq!(branches(&r, t.path()).unwrap().current.as_deref(), Some("fix/abc-1"));
    assert!(t.path().join("b.txt").exists(), "born from develop, not from main");
    assert!(zeus_git::remote_branches(&r, t.path()).unwrap().is_empty(), "no remote in this repo");
}

/// One git identity for the whole file (tests run in parallel and share the env var, H-86).
fn identity() {
    static CFG: std::sync::OnceLock<TempDir> = std::sync::OnceLock::new();
    let cfg = CFG.get_or_init(|| {
        let cfg = TempDir::new("gitcfg-branches");
        std::fs::write(cfg.path().join(".gitconfig"), "[user]\n\tname = Test\n\temail = test@example.com\n[init]\n\tdefaultBranch = main\n").unwrap();
        cfg
    });
    std::env::set_var("GIT_CONFIG_GLOBAL", cfg.path().join(".gitconfig"));
}

#[test]
fn switching_to_a_remote_only_branch_creates_it_tracking() {
    identity();
    let r = SystemRunner::default();
    let origin = TempDir::new("ramas-origin");
    std::fs::write(origin.path().join("a.txt"), "uno\n").unwrap();
    activate_history(&r, origin.path()).unwrap();
    create_branch(&r, origin.path(), "fix/abc-9").unwrap();
    switch_branch(&r, origin.path(), "main").unwrap();
    let clone = TempDir::new("ramas-clone");
    let out = r.run("git", &["clone".into(), origin.path().to_string_lossy().into_owned(), clone.path().join("c").to_string_lossy().into_owned()], None).unwrap();
    assert_eq!(out.status, 0, "{}", out.stderr);
    let c = clone.path().join("c");
    zeus_git::fetch(&r, &c).unwrap();
    assert!(zeus_git::remote_branches(&r, &c).unwrap().contains(&"origin/fix/abc-9".to_string()));
    switch_branch(&r, &c, "fix/abc-9").unwrap();
    assert_eq!(branches(&r, &c).unwrap().current.as_deref(), Some("fix/abc-9"));
}
