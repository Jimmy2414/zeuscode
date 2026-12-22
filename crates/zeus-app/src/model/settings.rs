use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

/// What the left panel shows under "Archivos": the file tree, or the folder Map.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LeftView {
    #[default]
    Files,
    Map,
}

/// How much of the window shows at once.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UiMode {
    /// Everything at hand: menu, icon column, tab strip and status bar (ZeusCode until 0.2.7).
    Full,
    /// One line on top, plain tabs, the side panel without icons; the rest through Ctrl+K.
    #[default]
    Calm,
    /// Only the code, centered; panels open with their shortcuts (Ctrl+B, Ctrl+J, Ctrl+L, Ctrl+K).
    Focus,
}

/// User settings, stored in `%APPDATA%\ZeusCode\settings.toml`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub appearance: Appearance,
    pub theme: Option<String>,
    pub lang: Option<String>,
    /// The user switched off live errors for JS/TS (the ~400 MB TypeScript server).
    #[serde(default)]
    pub ts_live_off: bool,
    /// Height of the bottom panel (output/terminal) in px; clamped on use.
    #[serde(default)]
    pub bottom_height: Option<f32>,
    /// Editor and terminal font size, maybe imported from another editor.
    #[serde(default)]
    pub font_size: Option<f32>,
    /// Last opened folders, newest first (Archivo → Recientes).
    #[serde(default)]
    pub recent_folders: Vec<String>,
    /// Files or Map in the left panel (Ver → Mapa).
    #[serde(default)]
    pub left_view: LeftView,
    /// Width of the Asistente panel in px; clamped on use.
    #[serde(default)]
    pub assistant_width: Option<f32>,
    /// The version whose update window got "Más tarde": it does not open by itself again.
    #[serde(default)]
    pub update_later: Option<String>,
    /// Completa / Calma / Foco.
    #[serde(default)]
    pub ui_mode: UiMode,
}

const MAX_RECENT: usize = 8;

fn same_folder(a: &str, b: &str) -> bool {
    let n = |s: &str| s.replace('\\', "/").trim_end_matches('/').to_lowercase();
    n(a) == n(b)
}

/// Puts `folder` first, drops its duplicate (case and slashes ignored, Windows-style) and keeps at most 8.
pub fn push_recent(list: &mut Vec<String>, folder: &str) {
    list.retain(|f| !same_folder(f, folder));
    list.insert(0, folder.to_string());
    list.truncate(MAX_RECENT);
}

pub fn settings_dir() -> PathBuf {
    zeus_core::paths::config_base().join("ZeusCode")
}

impl Settings {
    /// Missing or broken file → defaults (never a crash at startup).
    pub fn load(dir: &Path) -> Settings {
        std::fs::read_to_string(dir.join("settings.toml"))
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let text = toml::to_string(self).map_err(std::io::Error::other)?;
        std::fs::write(dir.join("settings.toml"), text)
    }
}

/// The folder ZeusCode opens at startup: the one it was given, or else the last project worked on
/// (the newest recent folder that still exists).
pub fn startup_folder(arg: Option<&str>, recents: &[String]) -> Option<PathBuf> {
    if let Some(a) = arg {
        return Some(PathBuf::from(a));
    }
    recents.iter().map(PathBuf::from).find(|p| p.is_dir())
}
