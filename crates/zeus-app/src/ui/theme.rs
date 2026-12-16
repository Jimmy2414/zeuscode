use gpui_kit::component::{Theme, ThemeMode, ThemeRegistry};
use gpui_kit::*;

use crate::model::settings::{Appearance, Settings};

/// Loads the bundled themes into the registry (once, at startup).
pub fn load_bundled(cx: &mut App) {
    let registry = ThemeRegistry::global_mut(cx);
    for json in super::themes::THEMES {
        let _ = registry.load_themes_from_str(json);
    }
}

/// Theme names for the picker, light ones first.
pub fn names(cx: &App) -> Vec<SharedString> {
    ThemeRegistry::global(cx).sorted_themes().into_iter().map(|t| t.name.clone()).collect()
}

/// Name of the bundled default theme (the page's colors).
pub const DEFAULT_THEME: &str = "ZeusCode";

/// The theme to apply: the user's choice, or "ZeusCode" when none is chosen and the appearance is dark.
pub fn effective_theme(settings: &Settings, system_dark: bool) -> Option<&str> {
    if let Some(name) = &settings.theme {
        return Some(name.as_str());
    }
    let dark = match settings.appearance {
        Appearance::Dark => true,
        Appearance::Light => false,
        Appearance::System => system_dark,
    };
    dark.then_some(DEFAULT_THEME)
}

/// Applies the saved appearance and theme; an unknown theme name falls back to the appearance.
pub fn apply(settings: &Settings, window: Option<&mut Window>, cx: &mut App) {
    match settings.appearance {
        Appearance::System => Theme::sync_system_appearance(window, cx),
        Appearance::Light => Theme::change(ThemeMode::Light, window, cx),
        Appearance::Dark => Theme::change(ThemeMode::Dark, window, cx),
    }
    if let Some(name) = effective_theme(settings, Theme::global(cx).is_dark()) {
        let config = ThemeRegistry::global(cx).themes().get(&SharedString::from(name.to_string())).cloned();
        if let Some(config) = config {
            Theme::update(cx, |theme| theme.apply_config(&config));
        }
    }
    if let Some(size) = settings.font_size {
        Theme::global_mut(cx).mono_font_size = px(size.clamp(10., 32.));
    }
    cx.refresh_windows();
}
