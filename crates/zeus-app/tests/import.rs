use zeus_app::model::import::{clamp_bottom_height, find_sources, match_theme, read_prefs, EditorKind};
use zeus_app::model::settings::Appearance;
use zeus_core::testutil::TempDir;

#[test]
fn jsonc_with_comments_and_trailing_commas() {
    let p = read_prefs(EditorKind::VsCode, "{ // x\n \"workbench.colorTheme\": \"Tokyo Night\", \"editor.fontSize\": 15, }").unwrap();
    assert_eq!(p.theme_hint.as_deref(), Some("Tokyo Night"));
    assert_eq!(p.font_size, Some(15.0));
    assert_eq!(p.appearance, Some(Appearance::Dark));
}

#[test]
fn broken_json_is_skipped() {
    assert!(read_prefs(EditorKind::VsCode, "{ nope").is_none());
    let appdata = TempDir::new("imp-broken");
    let home = TempDir::new("imp-broken-home");
    let dir = appdata.path().join("Code").join("User");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("settings.json"), "{ nope").unwrap();
    assert!(find_sources(appdata.path(), home.path()).is_empty());
}

#[test]
fn zed_theme_object_uses_mode() {
    let p = read_prefs(EditorKind::Zed, r#"{"theme":{"mode":"light","light":"Ayu Light","dark":"One Dark"},"buffer_font_size":15}"#).unwrap();
    assert_eq!(p.appearance, Some(Appearance::Light));
    assert_eq!(p.theme_hint.as_deref(), Some("Ayu Light"));
    assert_eq!(p.font_size, Some(15.0));
}

#[test]
fn zed_system_mode() {
    let p = read_prefs(EditorKind::Zed, r#"{"theme":{"mode":"system","light":"Ayu Light","dark":"One Dark"}}"#).unwrap();
    assert_eq!(p.appearance, Some(Appearance::System));
}

#[test]
fn match_theme_normalizes() {
    let available: Vec<String> = ["Tokyo Night", "Ayu Light", "Ayu Dark", "Gruvbox Dark"].iter().map(|s| s.to_string()).collect();
    assert_eq!(match_theme("tokyo-night", &available).as_deref(), Some("Tokyo Night"));
    assert_eq!(match_theme("Ayu Dark", &available).as_deref(), Some("Ayu Dark"));
    assert_eq!(match_theme("Default Dark Modern", &available), None);
}

#[test]
fn find_sources_only_existing() {
    let appdata = TempDir::new("imp-find");
    let home = TempDir::new("imp-find-home");
    let cursor = appdata.path().join("Cursor").join("User");
    std::fs::create_dir_all(&cursor).unwrap();
    std::fs::write(cursor.join("settings.json"), "{}").unwrap();
    let zed = appdata.path().join("Zed");
    std::fs::create_dir_all(&zed).unwrap();
    std::fs::write(zed.join("settings.json"), "{}").unwrap();
    let kinds: Vec<EditorKind> = find_sources(appdata.path(), home.path()).into_iter().map(|s| s.kind).collect();
    assert_eq!(kinds, vec![EditorKind::Cursor, EditorKind::Zed]);
}

#[test]
fn clamp_bottom_height_range() {
    assert_eq!(clamp_bottom_height(50., 800.), 120.);
    assert_eq!(clamp_bottom_height(900., 800.), 680.);
    assert_eq!(clamp_bottom_height(300., 800.), 300.);
    assert_eq!(clamp_bottom_height(300., 200.), 120.);
}
