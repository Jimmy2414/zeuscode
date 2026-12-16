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
    let cfg = TempDir::new("gitcfg-br");
    let f = cfg.path().join(".gitconfig");
    std::fs::write(&f, "[user]\n\tname = Test\n\temail = test@example.com\n[init]\n\tdefaultBranch = main\n").unwrap();
    std::env::set_var("GIT_CONFIG_GLOBAL", &f);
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
