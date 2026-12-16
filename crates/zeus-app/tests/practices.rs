//! 📐 Best-practices checklist of a project.
use zeus_app::model::practices::*;
use zeus_core::testutil::TempDir;

#[test]
fn a_bare_project_misses_most() {
    let t = TempDir::new("bp-bare");
    std::fs::write(t.path().join("package.json"), "{}").unwrap();
    let c = checklist(t.path());
    assert!(c.iter().all(|i| !i.ok || i.key == "practices.no_env_leak" || i.key == "practices.env_example"), "{c:?}");
}

#[test]
fn a_cared_project_passes() {
    let t = TempDir::new("bp-good");
    let p = t.path();
    std::fs::write(p.join("package.json"), r#"{"devDependencies":{"eslint":"9","prettier":"3","vitest":"3"}}"#).unwrap();
    std::fs::write(p.join(".gitignore"), "node_modules\n.env*\n").unwrap();
    std::fs::write(p.join("README.md"), "# x").unwrap();
    std::fs::write(p.join(".env.example"), "API=\n").unwrap();
    std::fs::create_dir_all(p.join(".github/workflows")).unwrap();
    std::fs::write(p.join(".github/workflows/ci.yml"), "on: push").unwrap();
    let c = checklist(p);
    assert!(c.iter().all(|i| i.ok), "{c:?}");
}

#[test]
fn env_not_ignored_is_flagged() {
    let t = TempDir::new("bp-env");
    std::fs::write(t.path().join(".env"), "SECRET=1").unwrap();
    std::fs::write(t.path().join(".gitignore"), "node_modules\n").unwrap();
    let c = checklist(t.path());
    assert!(!c.iter().find(|i| i.key == "practices.no_env_leak").unwrap().ok);
}
