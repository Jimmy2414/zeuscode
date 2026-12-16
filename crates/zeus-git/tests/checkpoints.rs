//! Checkpoints before an agent's turn (rediseño #5), against a real repo.
use std::path::Path;
use zeus_core::testutil::TempDir;
use zeus_core::{CommandRunner, SystemRunner};
use zeus_git::{activate_history, checkpoint, restore_checkpoint};

fn identity() {
    static CFG: std::sync::OnceLock<TempDir> = std::sync::OnceLock::new();
    let cfg = CFG.get_or_init(|| {
        let cfg = TempDir::new("gitcfg-cp");
        std::fs::write(cfg.path().join(".gitconfig"), "[user]\n\tname = Test\n\temail = test@example.com\n[init]\n\tdefaultBranch = main\n").unwrap();
        cfg
    });
    std::env::set_var("GIT_CONFIG_GLOBAL", cfg.path().join(".gitconfig"));
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap().replace("\r\n", "\n")
}

#[test]
fn restore_brings_back_files_and_removes_new_ones() {
    identity();
    let r = SystemRunner::default();
    let t = TempDir::new("cp-restore");
    std::fs::write(t.path().join("a.txt"), "uno\n").unwrap();
    std::fs::write(t.path().join("borrar.txt"), "x\n").unwrap();
    std::fs::write(t.path().join(".gitignore"), "node_modules/\n").unwrap();
    activate_history(&r, t.path()).unwrap();
    std::fs::write(t.path().join("a.txt"), "uno sin commit\n").unwrap(); // pending change, kept by the checkpoint
    std::fs::write(t.path().join("nuevo-mio.txt"), "mio\n").unwrap(); // untracked, also kept
    std::fs::create_dir_all(t.path().join("node_modules")).unwrap();
    std::fs::write(t.path().join("node_modules/lib.js"), "ignored\n").unwrap();
    let head_before = r.run("git", &["rev-parse".into(), "HEAD".into()], Some(t.path())).unwrap().stdout;

    let cp = checkpoint(&r, t.path()).unwrap();

    // The agent's turn: edits, deletes and creates.
    std::fs::write(t.path().join("a.txt"), "editado por el agente\n").unwrap();
    std::fs::remove_file(t.path().join("borrar.txt")).unwrap();
    std::fs::write(t.path().join("del-agente.txt"), "nuevo\n").unwrap();

    restore_checkpoint(&r, t.path(), &cp).unwrap();
    assert_eq!(read(&t.path().join("a.txt")), "uno sin commit\n");
    assert_eq!(read(&t.path().join("borrar.txt")), "x\n");
    assert_eq!(read(&t.path().join("nuevo-mio.txt")), "mio\n");
    assert!(!t.path().join("del-agente.txt").exists());
    assert!(t.path().join("node_modules/lib.js").exists(), "ignored files are never touched");
    let head_after = r.run("git", &["rev-parse".into(), "HEAD".into()], Some(t.path())).unwrap().stdout;
    assert_eq!(head_before, head_after, "no commit on the user's branch");
    let staged = r.run("git", &["diff".into(), "--cached".into(), "--name-only".into()], Some(t.path())).unwrap().stdout;
    assert_eq!(staged.trim(), "", "the user's stage is untouched");
}

#[test]
fn checkpoint_in_a_folder_without_git_is_an_error() {
    let t = TempDir::new("cp-nogit");
    assert!(checkpoint(&SystemRunner::default(), t.path()).is_err());
}
