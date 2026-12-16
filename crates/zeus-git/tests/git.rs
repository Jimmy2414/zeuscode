use zeus_core::testutil::TempDir;
use zeus_core::{CmdOutput, CommandRunner, FakeRunner, SystemRunner};
use zeus_git::{diff, log, push, unstage, DiffKind, GitProblem, activate_history, commit, is_repo, parse_status_v2, stage, status, FileState, GitError};

#[test]
fn parses_branch_and_ahead_behind() {
    let s = parse_status_v2("# branch.oid abc\n# branch.head main\n# branch.upstream origin/main\n# branch.ab +2 -1\n");
    assert_eq!(s.branch.as_deref(), Some("main"));
    assert_eq!((s.ahead, s.behind), (2, 1));
    assert!(s.changes.is_empty());
}

#[test]
fn detached_head_has_no_branch() {
    assert_eq!(parse_status_v2("# branch.head (detached)\n").branch, None);
}

#[test]
fn parses_changes_crlf_and_spaces() {
    let out = "1 .M N... 100644 100644 100644 abc abc src/mi archivo.ts\r\n\
? nuevo.ino\r\n\
u UU N... 100644 100644 100644 100644 a b c conflicto.ts\r\n\
2 R. N... 100644 100644 100644 abc abc R100 nuevo.ts\told.ts\r\n\
1 A. N... 000000 100644 100644 000 abc agregado.ts\r\n\
1 D. N... 100644 000000 000000 abc 000 borrado.ts\r\n";
    let c = parse_status_v2(out).changes;
    assert_eq!(c.len(), 6);
    assert_eq!(c[0].path, "src/mi archivo.ts");
    assert_eq!(c[0].state, FileState::Modified);
    assert!(!c[0].staged);
    assert_eq!(c[1].path, "nuevo.ino");
    assert_eq!(c[1].state, FileState::Untracked);
    assert_eq!(c[2].state, FileState::Conflicted);
    assert_eq!(c[2].path, "conflicto.ts");
    assert_eq!(c[3].state, FileState::Renamed { from: "old.ts".into() });
    assert_eq!(c[3].path, "nuevo.ts");
    assert!(c[3].staged);
    assert_eq!(c[4].state, FileState::Added);
    assert_eq!(c[5].state, FileState::Deleted);
}

#[test]
fn activate_history_requires_identity() {
    let f = FakeRunner::new();
    f.expect("git", &["config", "user.name"], CmdOutput { status: 1, ..Default::default() });
    f.expect("git", &["config", "user.email"], CmdOutput { status: 1, ..Default::default() });
    let t = TempDir::new("sketch");
    assert!(matches!(activate_history(&f, t.path()), Err(GitError::IdentityMissing)));
    assert!(f.calls().iter().all(|c| c.1.first().map(String::as_str) != Some("commit") && c.1.first().map(String::as_str) != Some("init")));
}

fn git(dir: &std::path::Path, args: &[&str]) {
    let a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    assert_eq!(SystemRunner::default().run("git", &a, Some(dir)).unwrap().status, 0);
}

#[test]
fn real_repo_roundtrip() {
    let r = SystemRunner::default();
    let t = TempDir::new("mi sketch");
    std::fs::write(t.path().join("mi sketch.ino"), "void setup(){}\n").unwrap();
    assert!(!is_repo(&r, t.path()));
    // Identity from a throwaway global config, so the test doesn't depend on (or touch) the machine's.
    with_identity();
    activate_history(&r, t.path()).unwrap();
    assert!(is_repo(&r, t.path()));
    assert!(status(&r, t.path()).unwrap().changes.is_empty());
    std::fs::write(t.path().join("nuevo archivo.h"), "// x\n").unwrap();
    stage(&r, t.path(), &["nuevo archivo.h".to_string()]).unwrap();
    commit(&r, t.path(), "Agrego header").unwrap();
    assert!(status(&r, t.path()).unwrap().changes.is_empty());
    git(t.path(), &["log", "-1", "--format=%s"]);
}

/// One throwaway identity for the whole file: the tests run in parallel and share the env var, so a
/// per-test config could be deleted while another test still uses it (a flaky failure, see H-86).
fn with_identity() {
    static CFG: std::sync::OnceLock<TempDir> = std::sync::OnceLock::new();
    let cfg = CFG.get_or_init(|| {
        let cfg = TempDir::new("gitcfg-git");
        std::fs::write(cfg.path().join(".gitconfig"), "[user]\n\tname = Test\n\temail = test@example.com\n").unwrap();
        cfg
    });
    std::env::set_var("GIT_CONFIG_GLOBAL", cfg.path().join(".gitconfig"));
}

#[test]
fn activate_history_excludes_build_output() {
    with_identity();
    let r = SystemRunner::default();
    let t = TempDir::new("blink");
    std::fs::write(t.path().join("blink.ino"), "void setup(){}\n").unwrap();
    std::fs::create_dir_all(t.path().join(".zeuscode/build")).unwrap();
    std::fs::write(t.path().join(".zeuscode/build/blink.ino.elf"), "bin").unwrap();
    activate_history(&r, t.path()).unwrap();
    let files = r.run("git", &["ls-files".to_string()], Some(t.path())).unwrap().stdout;
    assert!(!files.contains(".zeuscode/build"), "build output was committed: {files}");
    assert!(status(&r, t.path()).unwrap().changes.is_empty());
}

#[test]
fn accented_file_names_come_back_verbatim() {
    with_identity();
    let r = SystemRunner::default();
    let t = TempDir::new("acentos");
    std::fs::write(t.path().join("base.ino"), "").unwrap();
    activate_history(&r, t.path()).unwrap();
    std::fs::write(t.path().join("canción ñ.ino"), "").unwrap();
    let c = status(&r, t.path()).unwrap().changes;
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].path, "canción ñ.ino");
}

#[test]
fn parses_nul_separated_rename() {
    let out = "# branch.head main\x002 R. N... 100644 100644 100644 a b R100 nuevo.ts\x00old.ts\x00? otro.ino\x00";
    let c = parse_status_v2(out).changes;
    assert_eq!(c.len(), 2);
    assert_eq!(c[0].state, FileState::Renamed { from: "old.ts".into() });
    assert_eq!(c[1].path, "otro.ino");
}

#[test]
fn git_errors_have_spanish_text() {
    assert_eq!(GitError::IdentityMissing.message(zeus_core::Lang::Es), "Antes del primer commit, Git necesita tu nombre y tu email");
}

#[test]
fn git_runs_without_prompts() {
    let f = FakeRunner::new();
    f.expect("git", &["-c"], CmdOutput { stdout: "# branch.head main\0".into(), ..Default::default() });
    status(&f, std::path::Path::new(".")).unwrap();
    let envs = f.envs();
    assert_eq!(envs.len(), 1);
    assert!(envs[0].contains(&("GIT_TERMINAL_PROMPT".to_string(), "0".to_string())), "{envs:?}");
    assert!(envs[0].contains(&("LC_ALL".to_string(), "C".to_string())), "{envs:?}");
}

#[test]
fn empty_commit_message_is_rejected() {
    let f = FakeRunner::new();
    assert!(matches!(commit(&f, std::path::Path::new("."), "  \n "), Err(GitError::EmptyMessage)));
    assert!(f.calls().is_empty());
}

#[test]
fn diff_log_and_unstage_on_real_repo() {
    with_identity();
    let r = SystemRunner::default();
    let t = TempDir::new("difflog");
    std::fs::write(t.path().join("a.ino"), "uno\ndos\n").unwrap();
    activate_history(&r, t.path()).unwrap();
    std::fs::write(t.path().join("a.ino"), "uno\ndos\ntres\n").unwrap();
    let d = diff(&r, t.path(), "a.ino", false).unwrap();
    assert_eq!(d.iter().filter(|l| l.kind == DiffKind::Added).count(), 1, "{d:?}");
    stage(&r, t.path(), &["a.ino".to_string()]).unwrap();
    assert!(status(&r, t.path()).unwrap().changes[0].staged);
    assert_eq!(diff(&r, t.path(), "a.ino", true).unwrap().iter().filter(|l| l.kind == DiffKind::Added).count(), 1);
    unstage(&r, t.path(), &["a.ino".to_string()]).unwrap();
    assert!(!status(&r, t.path()).unwrap().changes[0].staged);
    assert_eq!(log(&r, t.path(), 10).unwrap().len(), 1);
    std::fs::write(t.path().join("mi archivo ñ.txt"), "hola\n").unwrap();
    let d = diff(&r, t.path(), "mi archivo ñ.txt", false).unwrap();
    assert_eq!(d.iter().filter(|l| l.kind == DiffKind::Added).map(|l| l.text.as_str()).collect::<Vec<_>>(), vec!["hola"]);
}

#[test]
fn log_of_unborn_repo_is_empty() {
    let r = SystemRunner::default();
    let t = TempDir::new("unborn");
    git(t.path(), &["init", "-q"]);
    assert!(log(&r, t.path(), 10).unwrap().is_empty());
    std::fs::write(t.path().join("x.txt"), "x").unwrap();
    stage(&r, t.path(), &["x.txt".to_string()]).unwrap();
    unstage(&r, t.path(), &["x.txt".to_string()]).unwrap();
    assert!(!status(&r, t.path()).unwrap().changes[0].staged);
}

#[test]
fn push_without_remote_explains() {
    with_identity();
    let r = SystemRunner::default();
    let t = TempDir::new("noremote");
    std::fs::write(t.path().join("a.txt"), "a").unwrap();
    activate_history(&r, t.path()).unwrap();
    assert!(matches!(push(&r, t.path()), Err(GitError::Problem(GitProblem::NoUpstream, _))));
}

#[test]
fn commit_detail_real_repo() {
    let t = TempDir::new("commit-detail");
    let d = t.path();
    git(d, &["init", "-q", "-b", "main"]);
    git(d, &["config", "user.name", "Test"]);
    git(d, &["config", "user.email", "t@t.t"]);
    std::fs::write(d.join("a.txt"), "uno\n").unwrap();
    git(d, &["add", "-A"]);
    git(d, &["commit", "-q", "-m", "primero"]);
    std::fs::write(d.join("a.txt"), "uno\ndos\ntres\n").unwrap();
    git(d, &["add", "-A"]);
    git(d, &["commit", "-q", "-m", "Arregla X\n\nPorque Y"]);
    let r = SystemRunner::default();
    let hash = zeus_git::log(&r, d, 1).unwrap()[0].hash.clone();
    let det = zeus_git::commit_detail(&r, d, &hash).unwrap();
    assert!(det.message.contains("Arregla X") && det.message.contains("Porque Y"), "{:?}", det.message);
    assert_eq!(det.files.len(), 1);
    assert_eq!((det.files[0].path.as_str(), det.files[0].status, det.files[0].added, det.files[0].removed), ("a.txt", 'M', 2, 0));
    let lines = zeus_git::commit_file_diff(&r, d, &hash, &det.files[0]).unwrap();
    assert_eq!(lines.iter().filter(|l| l.kind == DiffKind::Added).count(), 2);
    // the first commit (no parent) also works
    let first = zeus_git::log(&r, d, 2).unwrap()[1].hash.clone();
    assert_eq!(zeus_git::commit_detail(&r, d, &first).unwrap().files[0].status, 'A');
}

#[test]
fn merge_detail_uses_first_parent() {
    let t = TempDir::new("merge-detail");
    let d = t.path();
    git(d, &["init", "-q", "-b", "main"]);
    git(d, &["config", "user.name", "Test"]);
    git(d, &["config", "user.email", "t@t.t"]);
    std::fs::write(d.join("a.txt"), "uno\n").unwrap();
    git(d, &["add", "-A"]);
    git(d, &["commit", "-q", "-m", "base"]);
    git(d, &["checkout", "-q", "-b", "rama"]);
    std::fs::write(d.join("b.txt"), "nuevo\n").unwrap();
    git(d, &["add", "-A"]);
    git(d, &["commit", "-q", "-m", "en rama"]);
    git(d, &["checkout", "-q", "main"]);
    std::fs::write(d.join("c.txt"), "otro\n").unwrap();
    git(d, &["add", "-A"]);
    git(d, &["commit", "-q", "-m", "en main"]);
    git(d, &["merge", "-q", "--no-ff", "rama", "-m", "merge"]);
    let r = SystemRunner::default();
    let hash = zeus_git::log(&r, d, 1).unwrap()[0].hash.clone();
    let det = zeus_git::commit_detail(&r, d, &hash).unwrap();
    assert_eq!(det.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), vec!["b.txt"]);
}

#[test]
fn rename_diff_passes_both_paths() {
    let t = TempDir::new("rename-detail");
    let d = t.path();
    git(d, &["init", "-q", "-b", "main"]);
    git(d, &["config", "user.name", "Test"]);
    git(d, &["config", "user.email", "t@t.t"]);
    std::fs::create_dir_all(d.join("old")).unwrap();
    std::fs::write(d.join("old/a.ts"), "uno\ndos\ntres\ncuatro\ncinco\n").unwrap();
    git(d, &["add", "-A"]);
    git(d, &["commit", "-q", "-m", "base"]);
    std::fs::create_dir_all(d.join("new")).unwrap();
    std::fs::rename(d.join("old/a.ts"), d.join("new/a.ts")).unwrap();
    std::fs::write(d.join("new/a.ts"), "uno\ndos\ntres\ncuatro\ncinco\nseis\n").unwrap();
    git(d, &["add", "-A"]);
    git(d, &["commit", "-q", "-m", "mueve"]);
    let r = SystemRunner::default();
    let hash = zeus_git::log(&r, d, 1).unwrap()[0].hash.clone();
    let det = zeus_git::commit_detail(&r, d, &hash).unwrap();
    let f = &det.files[0];
    assert_eq!((f.path.as_str(), f.old_path.as_deref(), f.status), ("new/a.ts", Some("old/a.ts"), 'R'));
    let lines = zeus_git::commit_file_diff(&r, d, &hash, f).unwrap();
    assert_eq!(lines.iter().filter(|l| l.kind == DiffKind::Added).count(), 1, "solo la línea nueva, no el archivo entero");
}
