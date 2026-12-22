//! Traer cambios y resolver conflictos, against real temporary repos (a bare "server" + clones).
use std::path::{Path, PathBuf};
use zeus_core::testutil::TempDir;
use zeus_core::{CommandRunner, SystemRunner};
use zeus_git::{
    abort_merge, conflict_count, conflict_sides, finish_merge, incoming, integrate, mark_resolved, merge_state, parse_conflicts, parse_merge_tree, predict_conflicts,
    render_conflicts, status, take_side, Choice, MergeKind, Segment, Side, Strategy, SyncResult,
};

fn git(r: &SystemRunner, dir: &Path, args: &[&str]) -> String {
    let a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let out = r.run("git", &a, Some(dir)).unwrap();
    assert_eq!(out.status, 0, "git {args:?}: {}", out.stderr);
    out.stdout
}

fn identity() {
    static CFG: std::sync::OnceLock<TempDir> = std::sync::OnceLock::new();
    let cfg = CFG.get_or_init(|| {
        let cfg = TempDir::new("gitcfg-sync");
        std::fs::write(cfg.path().join(".gitconfig"), "[user]\n\tname = Test\n\temail = test@example.com\n[init]\n\tdefaultBranch = main\n[core]\n\tautocrlf = false\n").unwrap();
        cfg
    });
    std::env::set_var("GIT_CONFIG_GLOBAL", cfg.path().join(".gitconfig"));
}

/// A bare server with `page.txt` and two clones of it: `me` (the user) and `other` (a teammate).
struct World {
    _t: TempDir,
    me: PathBuf,
    other: PathBuf,
    r: SystemRunner,
}

fn world(name: &str) -> World {
    identity();
    let r = SystemRunner::default();
    let t = TempDir::new(name);
    let server = t.path().join("server.git");
    std::fs::create_dir_all(&server).unwrap();
    git(&r, &server, &["init", "--bare", "-b", "main"]);
    let seed = t.path().join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    git(&r, &seed, &["init", "-b", "main"]);
    std::fs::write(seed.join("page.txt"), "uno\ndos\ntres\n").unwrap();
    std::fs::write(seed.join("otro.txt"), "a\n").unwrap();
    git(&r, &seed, &["add", "-A"]);
    git(&r, &seed, &["commit", "-m", "inicio"]);
    git(&r, &seed, &["remote", "add", "origin", &server.to_string_lossy()]);
    git(&r, &seed, &["push", "-u", "origin", "main"]);
    let me = t.path().join("me");
    let other = t.path().join("other");
    git(&r, t.path(), &["clone", "-q", &server.to_string_lossy(), &me.to_string_lossy()]);
    git(&r, t.path(), &["clone", "-q", &server.to_string_lossy(), &other.to_string_lossy()]);
    World { _t: t, me, other, r }
}

fn commit_file(r: &SystemRunner, dir: &Path, file: &str, text: &str, msg: &str) {
    std::fs::write(dir.join(file), text).unwrap();
    git(r, dir, &["add", "-A"]);
    git(r, dir, &["commit", "-q", "-m", msg]);
}

#[test]
fn incoming_lists_commits_and_files_before_joining() {
    let w = world("sync-incoming");
    commit_file(&w.r, &w.other, "page.txt", "uno\nDOS\ntres\n", "cambia dos");
    commit_file(&w.r, &w.other, "nuevo.txt", "hola\n", "agrega nuevo");
    git(&w.r, &w.other, &["push", "-q"]);
    // Nothing known before fetching.
    assert!(incoming(&w.r, &w.me).unwrap().unwrap().commits.is_empty());
    zeus_git::fetch(&w.r, &w.me).unwrap();
    let inc = incoming(&w.r, &w.me).unwrap().unwrap();
    assert_eq!(inc.upstream, "origin/main");
    assert_eq!(inc.commits.len(), 2);
    assert_eq!(inc.commits[0].subject, "agrega nuevo");
    let mut paths: Vec<&str> = inc.files.iter().map(|f| f.path.as_str()).collect();
    paths.sort();
    assert_eq!(paths, ["nuevo.txt", "page.txt"]);
    assert_eq!(inc.files.iter().find(|f| f.path == "nuevo.txt").unwrap().status, 'A');
    // Nothing touched yet.
    assert_eq!(std::fs::read_to_string(w.me.join("page.txt")).unwrap(), "uno\ndos\ntres\n");
    assert_eq!(status(&w.r, &w.me).unwrap().behind, 2);
}

#[test]
fn no_upstream_means_no_incoming() {
    identity();
    let r = SystemRunner::default();
    let t = TempDir::new("sync-noup");
    git(&r, t.path(), &["init", "-b", "main"]);
    commit_file(&r, t.path(), "a.txt", "a\n", "a");
    assert_eq!(incoming(&r, t.path()).unwrap(), None);
    assert_eq!(predict_conflicts(&r, t.path()), None);
}

#[test]
fn fast_forward_keeps_local_changes() {
    let w = world("sync-ff");
    commit_file(&w.r, &w.other, "otro.txt", "b\n", "cambia otro");
    git(&w.r, &w.other, &["push", "-q"]);
    // Uncommitted work in another file must survive.
    std::fs::write(w.me.join("page.txt"), "uno\ndos\ntres\ncuatro\n").unwrap();
    zeus_git::fetch(&w.r, &w.me).unwrap();
    assert_eq!(predict_conflicts(&w.r, &w.me), Some(vec![]));
    assert_eq!(integrate(&w.r, &w.me, Strategy::Merge).unwrap(), SyncResult::Done);
    assert_eq!(std::fs::read_to_string(w.me.join("otro.txt")).unwrap(), "b\n");
    assert_eq!(std::fs::read_to_string(w.me.join("page.txt")).unwrap(), "uno\ndos\ntres\ncuatro\n");
    assert_eq!(status(&w.r, &w.me).unwrap().behind, 0);
}

/// Both sides changed line 2 of page.txt and committed.
fn diverged(name: &str) -> World {
    let w = world(name);
    commit_file(&w.r, &w.other, "page.txt", "uno\nDOS ellos\ntres\n", "ellos");
    git(&w.r, &w.other, &["push", "-q"]);
    commit_file(&w.r, &w.me, "page.txt", "uno\nDOS mio\ntres\n", "mio");
    zeus_git::fetch(&w.r, &w.me).unwrap();
    w
}

#[test]
fn predicts_the_clash_without_touching_anything() {
    let w = diverged("sync-predict");
    assert_eq!(predict_conflicts(&w.r, &w.me), Some(vec!["page.txt".to_string()]));
    assert_eq!(merge_state(&w.r, &w.me).unwrap(), None);
    assert_eq!(std::fs::read_to_string(w.me.join("page.txt")).unwrap(), "uno\nDOS mio\ntres\n");
}

#[test]
fn merge_stops_on_conflict_then_resolves_and_finishes() {
    let w = diverged("sync-merge");
    let res = integrate(&w.r, &w.me, Strategy::Merge).unwrap();
    assert_eq!(res, SyncResult::Conflicts(vec!["page.txt".into()]));
    let st = merge_state(&w.r, &w.me).unwrap().unwrap();
    assert_eq!(st.kind, MergeKind::Merge);
    assert_eq!(st.conflicts, ["page.txt"]);
    let text = std::fs::read_to_string(w.me.join("page.txt")).unwrap();
    assert_eq!(conflict_count(&text), 1);
    // Not finished while a conflict is left.
    assert_eq!(finish_merge(&w.r, &w.me, MergeKind::Merge).unwrap(), SyncResult::Conflicts(vec!["page.txt".into()]));
    let segs = parse_conflicts(&text);
    std::fs::write(w.me.join("page.txt"), render_conflicts(&segs, &[Some(Choice::Both)])).unwrap();
    mark_resolved(&w.r, &w.me, "page.txt").unwrap();
    assert_eq!(finish_merge(&w.r, &w.me, MergeKind::Merge).unwrap(), SyncResult::Done);
    assert_eq!(merge_state(&w.r, &w.me).unwrap(), None);
    assert_eq!(std::fs::read_to_string(w.me.join("page.txt")).unwrap(), "uno\nDOS mio\nDOS ellos\ntres\n");
    let st = status(&w.r, &w.me).unwrap();
    assert_eq!((st.ahead, st.behind), (2, 0));
}

#[test]
fn abort_puts_everything_back() {
    let w = diverged("sync-abort");
    integrate(&w.r, &w.me, Strategy::Merge).unwrap();
    abort_merge(&w.r, &w.me, MergeKind::Merge).unwrap();
    assert_eq!(merge_state(&w.r, &w.me).unwrap(), None);
    assert_eq!(std::fs::read_to_string(w.me.join("page.txt")).unwrap(), "uno\nDOS mio\ntres\n");
}

#[test]
fn rebase_conflict_then_take_a_side_and_continue() {
    let w = diverged("sync-rebase");
    let res = integrate(&w.r, &w.me, Strategy::Rebase).unwrap();
    assert_eq!(res, SyncResult::Conflicts(vec!["page.txt".into()]));
    assert_eq!(merge_state(&w.r, &w.me).unwrap().unwrap().kind, MergeKind::Rebase);
    // In a rebase git's "theirs" is the user's own commit.
    take_side(&w.r, &w.me, "page.txt", Side::Theirs).unwrap();
    assert_eq!(finish_merge(&w.r, &w.me, MergeKind::Rebase).unwrap(), SyncResult::Done);
    assert_eq!(merge_state(&w.r, &w.me).unwrap(), None);
    assert_eq!(std::fs::read_to_string(w.me.join("page.txt")).unwrap(), "uno\nDOS mio\ntres\n");
    let st = status(&w.r, &w.me).unwrap();
    assert_eq!((st.ahead, st.behind), (1, 0));
}

#[test]
fn deleted_on_one_side() {
    let w = world("sync-deleted");
    git(&w.r, &w.other, &["rm", "-q", "otro.txt"]);
    git(&w.r, &w.other, &["commit", "-q", "-m", "borra otro"]);
    git(&w.r, &w.other, &["push", "-q"]);
    commit_file(&w.r, &w.me, "otro.txt", "cambiado\n", "cambia otro");
    zeus_git::fetch(&w.r, &w.me).unwrap();
    assert_eq!(integrate(&w.r, &w.me, Strategy::Merge).unwrap(), SyncResult::Conflicts(vec!["otro.txt".into()]));
    assert_eq!(conflict_sides(&w.r, &w.me, "otro.txt").unwrap(), (true, false));
    take_side(&w.r, &w.me, "otro.txt", Side::Theirs).unwrap();
    assert!(!w.me.join("otro.txt").exists());
    assert_eq!(finish_merge(&w.r, &w.me, MergeKind::Merge).unwrap(), SyncResult::Done);
}

#[test]
fn merge_tree_output() {
    assert_eq!(parse_merge_tree("abc123\npage.txt\nsrc/a.ts\n\n"), ["page.txt", "src/a.ts"]);
    assert!(parse_merge_tree("abc123\n").is_empty());
}

#[test]
fn parses_blocks_and_writes_choices() {
    let text = "a\n<<<<<<< HEAD\nmio\n=======\nellos\n>>>>>>> origin/main\nb\n<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> origin/main\n";
    let segs = parse_conflicts(text);
    assert_eq!(segs.len(), 4);
    match &segs[1] {
        Segment::Conflict(c) => {
            assert_eq!((c.ours.as_str(), c.theirs.as_str()), ("mio\n", "ellos\n"));
            assert_eq!((c.ours_label.as_str(), c.theirs_label.as_str()), ("HEAD", "origin/main"));
        }
        _ => panic!(),
    }
    // Unchosen blocks keep their markers: rendering without choices gives the same text back.
    assert_eq!(render_conflicts(&segs, &[]), text);
    assert_eq!(render_conflicts(&segs, &[Some(Choice::Ours), Some(Choice::Theirs)]), "a\nmio\nb\ny\n");
    assert_eq!(render_conflicts(&segs, &[Some(Choice::BothTheirsFirst), Some(Choice::Custom("z".into()))]), "a\nellos\nmio\nb\nz\n");
    assert_eq!(conflict_count(&render_conflicts(&segs, &[Some(Choice::Ours)])), 1);
}

#[test]
fn diff3_and_crlf_and_broken_markers() {
    let text = "<<<<<<< HEAD\r\nmio\r\n||||||| base\r\nviejo\r\n=======\r\nellos\r\n>>>>>>> otra\r\nfin\r\n";
    let segs = parse_conflicts(text);
    match &segs[0] {
        Segment::Conflict(c) => assert_eq!(c.base.as_deref(), Some("viejo\r\n")),
        _ => panic!(),
    }
    assert_eq!(render_conflicts(&segs, &[]), text);
    assert_eq!(render_conflicts(&segs, &[Some(Choice::Both)]), "mio\r\nellos\r\nfin\r\n");
    // A block without its end stays as plain text: no line is lost.
    let broken = "a\n<<<<<<< HEAD\nb\n";
    assert_eq!(conflict_count(broken), 0);
    assert_eq!(render_conflicts(&parse_conflicts(broken), &[]), broken);
}
