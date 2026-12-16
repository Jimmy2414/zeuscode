use zeus_app::model::settings::{Appearance, Settings};
use zeus_app::ui::theme::effective_theme;

#[test]
fn zeuscode_theme_parses_and_is_named() {
    let v: serde_json::Value = serde_json::from_str(include_str!("../../../assets/themes/zeuscode.json")).unwrap();
    let t = &v["themes"][0];
    assert_eq!(t["name"], "ZeusCode");
    assert_eq!(t["mode"], "dark");
    assert_eq!(t["highlight"]["syntax"]["keyword"]["color"], "#c792ea");
}

#[test]
fn default_theme_name_when_none() {
    let dark = Settings { appearance: Appearance::Dark, ..Settings::default() };
    assert_eq!(effective_theme(&dark, false), Some("ZeusCode"));
    let system = Settings::default();
    assert_eq!(effective_theme(&system, true), Some("ZeusCode"));
    assert_eq!(effective_theme(&system, false), None);
    let light = Settings { appearance: Appearance::Light, ..Settings::default() };
    assert_eq!(effective_theme(&light, true), None);
    let own = Settings { theme: Some("Tokyo Night".into()), ..Settings::default() };
    assert_eq!(effective_theme(&own, true), Some("Tokyo Night"));
}
