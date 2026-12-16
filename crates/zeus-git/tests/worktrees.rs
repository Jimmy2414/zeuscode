//! Worktrees of the chats (2-B.2 Task 1), against real temporary repos.
use std::path::Path;
use zeus_core::testutil::TempDir;
use zeus_core::{CommandRunner, SystemRunner};
use zeus_git::{merge_base, show_file, activate_history, changed_files, commit_all_in, merge_branch, parse_worktrees, remove_worktree, worktrees, MergeResult};

fn git(r: &SystemRunner, dir: &Path, args: &[&str]) -> String {
    let a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let out = r.run("git", &a, Some(dir)).unwrap();
    assert_eq!(out.status, 0, "git {args:?}: {}", out.stderr);
    out.stdout
}

/// A repo with `a.txt` committed and a worktree `.claude/worktrees/w1` on branch `wt-1`.
/// One git identity for every test of this file: tests run in parallel and share the env var.
fn identity() {
    static CFG: std::sync::OnceLock<TempDir> = std::sync::OnceLock::new();
    let cfg = CFG.get_or_init(|| {
        let cfg = TempDir::new("gitcfg-wt");
        std::fs::write(cfg.path().join(".gitconfig"), "[user]\n\tname = Test\n\temail = test@example.com\n[init]\n\tdefaultBranch = main\n").unwrap();
        cfg
    });
    std::env::set_var("GIT_CONFIG_GLOBAL", cfg.path().join(".gitconfig"));
}

fn setup(name: &str) -> (TempDir, SystemRunner) {
    identity();
    let r = SystemRunner::default();
    let t = TempDir::new(name);
    std::fs::write(t.path().join("a.txt"), "uno\ndos\n").unwrap();
    std::fs::write(t.path().join(".gitignore"), ".claude/\n").unwrap();
    activate_history(&r, t.path()).unwrap();
    git(&r, t.path(), &["worktree", "add", "-b", "wt-1", ".claude/worktrees/w1"]);
    (t, r)
}

#[test]
fn parse_porcelain() {
    let text = "worktree C:/p\nHEAD abc\nbranch refs/heads/main\n\nworktree C:/p/.claude/worktrees/w1\nHEAD def\ndetached\n\n";
    let v = parse_worktrees(text);
    assert_eq!(v.len(), 2);
    assert_eq!(v[0].branch.as_deref(), Some("main"));
    assert!(v[1].path.ends_with("w1"));
    assert_eq!(v[1].branch, None);
}

#[test]
fn lists_and_merges_clean() {
    let (t, r) = setup("wt-merge");
    let wt = t.path().join(".claude/worktrees/w1");
    let list = worktrees(&r, t.path()).unwrap();
    assert!(list.iter().any(|w| w.branch.as_deref() == Some("wt-1")), "{list:?}");
    std::fs::write(wt.join("b.txt"), "nuevo\n").unwrap();
    assert_eq!(changed_files(&r, t.path(), &wt, "wt-1").unwrap(), vec!["b.txt".to_string()]);
    assert!(commit_all_in(&r, &wt, "Chat: prueba").unwrap());
    assert!(!commit_all_in(&r, &wt, "Chat: nada").unwrap(), "nothing left to commit");
    assert_eq!(merge_branch(&r, t.path(), "wt-1", "Unir chat: prueba").unwrap(), MergeResult::Merged);
    assert_eq!(std::fs::read_to_string(t.path().join("b.txt")).unwrap().trim(), "nuevo");
}

#[test]
fn merge_conflict_aborts() {
    let (t, r) = setup("wt-conflict");
    let wt = t.path().join(".claude/worktrees/w1");
    std::fs::write(wt.join("a.txt"), "uno\nDOS copia\n").unwrap();
    commit_all_in(&r, &wt, "Chat: copia").unwrap();
    std::fs::write(t.path().join("a.txt"), "uno\nDOS raiz\n").unwrap();
    git(&r, t.path(), &["commit", "-am", "raiz"]);
    let res = merge_branch(&r, t.path(), "wt-1", "Unir chat").unwrap();
    assert_eq!(res, MergeResult::Conflicts(vec!["a.txt".to_string()]));
    assert_eq!(git(&r, t.path(), &["status", "--porcelain"]).trim(), "", "repo left as it was");
    assert_eq!(std::fs::read_to_string(t.path().join("a.txt")).unwrap().replace("\r\n", "\n"), "uno\nDOS raiz\n");
}

#[test]
fn remove_deletes_copy_and_branch() {
    let (t, r) = setup("wt-remove");
    let wt = t.path().join(".claude/worktrees/w1");
    std::fs::write(wt.join("c.txt"), "sin commit\n").unwrap();
    remove_worktree(&r, t.path(), &wt, "wt-1").unwrap();
    assert!(!wt.exists());
    assert!(!git(&r, t.path(), &["branch"]).contains("wt-1"));
}

#[test]
fn base_and_old_text_of_a_copy() {
    let (t, r) = setup("wt-base");
    let wt = t.path().join(".claude/worktrees/w1");
    std::fs::write(wt.join("a.txt"), "uno\ncambiado\n").unwrap();
    commit_all_in(&r, &wt, "Chat").unwrap();
    let base = merge_base(&r, t.path(), "wt-1").unwrap();
    assert_eq!(show_file(&r, t.path(), &base, "a.txt").unwrap().map(|s| s.replace("\r\n", "\n")).as_deref(), Some("uno\ndos\n"));
    assert_eq!(show_file(&r, t.path(), &base, "nuevo.txt").unwrap(), None);
}
