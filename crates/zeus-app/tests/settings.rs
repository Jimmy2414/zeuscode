use zeus_app::model::settings::{push_recent, Appearance, LeftView, Settings, UiMode};
use zeus_core::testutil::TempDir;

#[test]
fn defaults_to_system() {
    let s = Settings::default();
    assert_eq!(s.appearance, Appearance::System);
    assert_eq!(s.theme, None);
}

#[test]
fn missing_file_is_default() {
    let d = TempDir::new("cfg");
    assert_eq!(Settings::load(d.path()), Settings::default());
}

#[test]
fn roundtrip_save_load() {
    let d = TempDir::new("cfg");
    let s = Settings { appearance: Appearance::Dark, theme: Some("Tokyo Night".into()), lang: Some("es".into()), ts_live_off: true, bottom_height: Some(300.), font_size: Some(15.), recent_folders: vec!["C:/a".into()], left_view: LeftView::Files, assistant_width: None, update_later: Some("0.2.3".into()), ui_mode: UiMode::Focus };
    s.save(d.path()).unwrap();
    assert_eq!(Settings::load(d.path()), s);
}

#[test]
fn broken_file_falls_back_to_default() {
    let d = TempDir::new("cfg");
    std::fs::write(d.path().join("settings.toml"), "appearance = 42 [[[").unwrap();
    assert_eq!(Settings::load(d.path()), Settings::default());
}

#[test]
fn ts_live_is_on_by_default_and_old_files_still_load() {
    assert!(!Settings::default().ts_live_off);
    let d = TempDir::new("cfg");
    std::fs::write(d.path().join("settings.toml"), "appearance = \"dark\"\ntheme = \"Tokyo Night\"\n").unwrap();
    let s = Settings::load(d.path());
    assert_eq!(s.theme.as_deref(), Some("Tokyo Night"), "a file without the new key must not reset the rest");
    assert!(!s.ts_live_off);
}

#[test]
fn old_file_without_new_fields_loads() {
    let d = TempDir::new("cfg-old");
    std::fs::write(d.path().join("settings.toml"), "appearance = \"dark\"\n").unwrap();
    let s = Settings::load(d.path());
    assert_eq!(s.appearance, Appearance::Dark);
    assert_eq!(s.bottom_height, None);
    assert_eq!(s.font_size, None);
}

#[test]
fn push_recent_moves_to_front() {
    let mut l = vec!["C:/a".to_string(), "C:/b".to_string()];
    push_recent(&mut l, "C:/b");
    assert_eq!(l, vec!["C:/b".to_string(), "C:/a".to_string()]);
}

#[test]
fn push_recent_dedups_case_and_slashes() {
    let mut l = vec!["C:\\Users\\Juan\\App".to_string()];
    push_recent(&mut l, "c:/users/juan/app");
    assert_eq!(l, vec!["c:/users/juan/app".to_string()]);
}

#[test]
fn push_recent_caps_at_8() {
    let mut l = Vec::new();
    for i in 0..10 {
        push_recent(&mut l, &format!("C:/p{i}"));
    }
    assert_eq!(l.len(), 8);
    assert_eq!(l[0], "C:/p9");
    assert_eq!(l[7], "C:/p2");
}

#[test]
fn old_file_without_recent_loads() {
    let d = TempDir::new("cfg-recent");
    std::fs::write(d.path().join("settings.toml"), "appearance = \"light\"\n").unwrap();
    assert!(Settings::load(d.path()).recent_folders.is_empty());
}

#[test]
fn left_view_roundtrips_and_defaults_to_files() {
    // an old settings.toml without the key
    let old: Settings = toml::from_str("appearance = \"dark\"\n").unwrap();
    assert_eq!(old.left_view, LeftView::Files);
    let t = TempDir::new("leftview");
    let s = Settings { left_view: LeftView::Map, ..Settings::default() };
    s.save(t.path()).unwrap();
    assert_eq!(Settings::load(t.path()).left_view, LeftView::Map);
}

#[test]
fn assistant_width_roundtrips() {
    let t = TempDir::new("assistant-width");
    let s = Settings { assistant_width: Some(420.), ..Settings::default() };
    s.save(t.path()).unwrap();
    assert_eq!(Settings::load(t.path()), s);
    // an old settings.toml without the key
    let old: Settings = toml::from_str("appearance = \"dark\"\n").unwrap();
    assert_eq!(old.assistant_width, None);
}

#[test]
fn startup_opens_the_last_project_that_still_exists() {
    use zeus_app::model::settings::startup_folder;
    let t = TempDir::new("last project");
    let real = t.path().join("mi-app");
    std::fs::create_dir_all(&real).unwrap();
    let gone = t.path().join("borrado").to_string_lossy().into_owned();
    let recents = vec![gone.clone(), real.to_string_lossy().into_owned()];
    // No folder given: the newest recent one that still exists.
    assert_eq!(startup_folder(None, &recents), Some(real.clone()));
    // A folder given on the command line always wins.
    assert_eq!(startup_folder(Some("C:/otra"), &recents), Some(std::path::PathBuf::from("C:/otra")));
    // Nothing recent left: start empty.
    assert_eq!(startup_folder(None, &[gone]), None);
    assert_eq!(startup_folder(None, &[]), None);
}

#[test]
fn ui_mode_defaults_to_calm_and_is_saved() {
    assert_eq!(Settings::default().ui_mode, UiMode::Calm);
    let d = TempDir::new("cfg");
    std::fs::write(d.path().join("settings.toml"), "ui_mode = \"full\"\n").unwrap();
    assert_eq!(Settings::load(d.path()).ui_mode, UiMode::Full);
    std::fs::write(d.path().join("settings.toml"), "appearance = \"dark\"\n").unwrap();
    assert_eq!(Settings::load(d.path()).ui_mode, UiMode::Calm, "an old settings file opens in Calma");
}
