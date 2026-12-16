use zeus_app::model::bar::{bar_layout, dev_url, package_scripts, BarKind};
use zeus_app::model::files::ProjectKind;

#[test]
fn sketch_shows_board_and_serial() {
    let b = bar_layout(ProjectKind::Sketch, false, Vec::new());
    assert_eq!(b.kind, BarKind::Board);
    assert!(b.show_board && b.show_serial && b.show_run);
    assert_eq!(b.run_key, "run.button");
}

#[test]
fn node_hides_board_and_lists_scripts() {
    let b = bar_layout(ProjectKind::Node, false, vec!["dev".into(), "build".into()]);
    assert_eq!(b.kind, BarKind::Node);
    assert!(b.show_run && !b.show_board && !b.show_serial);
    assert_eq!(b.run_key, "run.execute");
    assert_eq!(b.scripts, vec!["dev".to_string(), "build".to_string()]);
}

#[test]
fn other_has_no_run_unless_a_js_file_is_open() {
    let b = bar_layout(ProjectKind::Other, false, Vec::new());
    assert_eq!(b.kind, BarKind::Plain);
    assert!(!b.show_run && !b.show_board && !b.show_serial);
    // A loose .js/.ts file still runs with node.
    let b = bar_layout(ProjectKind::Other, true, Vec::new());
    assert_eq!(b.kind, BarKind::Node);
    assert!(b.show_run);
}

#[test]
fn scripts_order_dev_first() {
    let pkg = r#"{"scripts":{"lint":"eslint","build":"next build","start":"next start","dev":"next dev"}}"#;
    assert_eq!(package_scripts(pkg), vec!["dev", "start", "build", "lint"]);
    assert!(package_scripts("{}").is_empty());
    assert!(package_scripts("no es json").is_empty());
}

#[test]
fn dev_url_from_next_and_vite() {
    assert_eq!(dev_url("   - Local:        http://localhost:3000").as_deref(), Some("http://localhost:3000"));
    assert_eq!(dev_url("  \u{1b}[32m➜\u{1b}[39m  Local:   http://localhost:5173/").as_deref(), Some("http://localhost:5173"));
    assert_eq!(dev_url("ready on http://127.0.0.1:8080, url: x").as_deref(), Some("http://127.0.0.1:8080"));
    assert_eq!(dev_url("compiled successfully"), None);
}
