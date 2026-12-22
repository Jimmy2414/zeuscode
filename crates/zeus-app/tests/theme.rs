use zeus_app::model::settings::{Appearance, Settings, UiMode};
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
fn minimal_themes_parse_dark_and_light() {
    let v: serde_json::Value = serde_json::from_str(include_str!("../../../assets/themes/zeuscode-minimal.json")).unwrap();
    assert_eq!(v["themes"][0]["name"], "ZeusCode Mínimo");
    assert_eq!(v["themes"][0]["mode"], "dark");
    assert_eq!(v["themes"][1]["name"], "ZeusCode Mínimo claro");
    assert_eq!(v["themes"][1]["mode"], "light");
    // One accent only: the primary button and the ring are the same yellow.
    assert_eq!(v["themes"][0]["colors"]["primary.background"], v["themes"][0]["colors"]["ring"]);
}

#[test]
fn calm_and_focus_use_the_minimal_theme() {
    let calm = Settings::default();
    assert_eq!(calm.ui_mode, UiMode::Calm);
    assert_eq!(effective_theme(&calm, true), Some("ZeusCode Mínimo"));
    assert_eq!(effective_theme(&calm, false), Some("ZeusCode Mínimo claro"));
    let focus = Settings { ui_mode: UiMode::Focus, appearance: Appearance::Light, ..Settings::default() };
    assert_eq!(effective_theme(&focus, true), Some("ZeusCode Mínimo claro"));
    let own = Settings { theme: Some("Ayu".into()), ..Settings::default() };
    assert_eq!(effective_theme(&own, true), Some("Ayu"));
}

#[test]
fn default_theme_name_when_none() {
    let full = || Settings { ui_mode: UiMode::Full, ..Settings::default() };
    let dark = Settings { appearance: Appearance::Dark, ..full() };
    assert_eq!(effective_theme(&dark, false), Some("ZeusCode"));
    let system = full();
    assert_eq!(effective_theme(&system, true), Some("ZeusCode"));
    assert_eq!(effective_theme(&system, false), None);
    let light = Settings { appearance: Appearance::Light, ..full() };
    assert_eq!(effective_theme(&light, true), None);
    let own = Settings { theme: Some("Tokyo Night".into()), ..full() };
    assert_eq!(effective_theme(&own, true), Some("Tokyo Night"));
}
