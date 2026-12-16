//! Per-project settings (Linear filters, plans folder), kept outside the project.
use std::path::Path;
use zeus_app::model::project_config::*;
use zeus_core::testutil::TempDir;

#[test]
fn round_trip_per_project() {
    let dir = TempDir::new("pcfg");
    let a = Path::new(r"C:\a");
    let mut c = ProjectConfig::load(dir.path(), a);
    assert_eq!(c, ProjectConfig::default());
    c.linear_team = Some("t1".into());
    c.plans_dir = Some("docs/plans".into());
    c.save(dir.path(), a).unwrap();
    assert_eq!(ProjectConfig::load(dir.path(), a), c);
    assert_eq!(ProjectConfig::load(dir.path(), Path::new(r"C:\b")), ProjectConfig::default(), "other project");
}

#[test]
fn plans_folder_is_found() {
    let t = TempDir::new("plans-find");
    std::fs::create_dir_all(t.path().join("docs/plans")).unwrap();
    std::fs::write(t.path().join("docs/plans/a.md"), "# A").unwrap();
    assert_eq!(find_plans_dir(t.path(), None).as_deref(), Some(Path::new("docs/plans")));
    std::fs::create_dir_all(t.path().join("mis-planes")).unwrap();
    assert_eq!(find_plans_dir(t.path(), Some("mis-planes")).as_deref(), Some(Path::new("mis-planes")), "the chosen one wins");
}
