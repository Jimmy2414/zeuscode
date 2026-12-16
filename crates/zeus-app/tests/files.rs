use zeus_app::model::files::{project_kind, scan, FileNode, ProjectKind};
use zeus_core::testutil::TempDir;

fn names(nodes: &[FileNode]) -> Vec<String> {
    nodes.iter().map(|n| n.name.clone()).collect()
}

fn count(nodes: &[FileNode]) -> usize {
    nodes.iter().map(|n| 1 + count(&n.children)).sum()
}

#[test]
fn hides_heavy_folders() {
    let t = TempDir::new("proj");
    for d in ["node_modules", ".git", ".zeuscode/build", "src"] {
        std::fs::create_dir_all(t.path().join(d)).unwrap();
    }
    std::fs::write(t.path().join("node_modules/a.js"), "").unwrap();
    std::fs::write(t.path().join("src/app.ts"), "").unwrap();
    let tree = scan(t.path(), 5000);
    assert_eq!(names(&tree), vec!["src"]);
    assert_eq!(names(&tree[0].children), vec!["app.ts"]);
    assert!(tree[0].is_dir);
}

#[test]
fn folders_first_case_insensitive() {
    let t = TempDir::new("orden");
    for f in ["b.ts", "A.ts"] {
        std::fs::write(t.path().join(f), "").unwrap();
    }
    for d in ["zeta", "Alpha"] {
        std::fs::create_dir_all(t.path().join(d)).unwrap();
    }
    assert_eq!(names(&scan(t.path(), 5000)), vec!["Alpha", "zeta", "A.ts", "b.ts"]);
}

#[test]
fn stops_at_max_entries() {
    let t = TempDir::new("muchos");
    for i in 0..50 {
        std::fs::write(t.path().join(format!("f{i}.ts")), "").unwrap();
    }
    assert_eq!(count(&scan(t.path(), 10)), 10);
}

#[test]
fn detects_project_kind() {
    let s = TempDir::new("blink");
    std::fs::write(s.path().join("blink.ino"), "").unwrap();
    assert_eq!(project_kind(s.path()), ProjectKind::Sketch);
    let n = TempDir::new("web");
    std::fs::write(n.path().join("package.json"), "{}").unwrap();
    assert_eq!(project_kind(n.path()), ProjectKind::Node);
    let o = TempDir::new("vacia");
    assert_eq!(project_kind(o.path()), ProjectKind::Other);
}

#[test]
fn real_path_has_no_verbatim_prefix() {
    // canonicalize() on Windows returns \\?\C:\... which node, npm and others reject.
    let t = TempDir::new("canon");
    let p = zeus_app::model::files::real_path(t.path());
    assert!(!p.to_string_lossy().starts_with(r"\\?\"), "{}", p.display());
    assert!(p.is_absolute());
    assert_eq!(zeus_app::model::files::real_path(std::path::Path::new(r"\\?\C:\x\y")), std::path::PathBuf::from(r"C:\x\y"));
}

// UI como la página, Task 2: file icons tinted by extension.

#[test]
fn file_tint_by_extension() {
    use zeus_app::model::files::{file_tint, FileTint};
    assert_eq!(file_tint("page.tsx"), FileTint::Cyan);
    assert_eq!(file_tint("route.ts"), FileTint::Cyan);
    assert_eq!(file_tint("app.js"), FileTint::Yellow);
    assert_eq!(file_tint("app.MJS"), FileTint::Yellow);
    assert_eq!(file_tint("package.json"), FileTint::Orange);
    assert_eq!(file_tint("globals.css"), FileTint::Violet);
    assert_eq!(file_tint("README.md"), FileTint::Muted);
    assert_eq!(file_tint("blink.ino"), FileTint::Green);
    assert_eq!(file_tint("main.cpp"), FileTint::Green);
    assert_eq!(file_tint("LICENSE"), FileTint::Plain);
    assert_eq!(file_tint("Cargo.lock"), FileTint::Plain);
}

#[test]
fn scan_hides_claude_worktrees_keeps_claude() {
    let t = TempDir::new("wt-scan");
    std::fs::create_dir_all(t.path().join(".claude/worktrees/w1")).unwrap();
    std::fs::write(t.path().join(".claude/worktrees/w1/a.ts"), "x").unwrap();
    std::fs::write(t.path().join(".claude/settings.json"), "{}").unwrap();
    std::fs::create_dir_all(t.path().join("src/worktrees")).unwrap();
    let tree = scan(t.path(), 5000);
    let claude = tree.iter().find(|n| n.name == ".claude").expect(".claude stays");
    assert_eq!(names(&claude.children), vec!["settings.json"]);
    let src = tree.iter().find(|n| n.name == "src").unwrap();
    assert_eq!(names(&src.children), vec!["worktrees"], "only .claude\\worktrees is hidden");
}
