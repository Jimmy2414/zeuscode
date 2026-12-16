//! Reads the theme and font size from other editors (VS Code, Cursor, Antigravity, Zed).
//! Only reads their files; never writes them.
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::model::settings::Appearance;

const BOTTOM_MIN: f32 = 120.;

/// Keeps the bottom panel between 120 px and the center height minus 120 px (the editor never vanishes).
pub fn clamp_bottom_height(h: f32, center_height: f32) -> f32 {
    let max = center_height - BOTTOM_MIN;
    if max < BOTTOM_MIN {
        return BOTTOM_MIN;
    }
    h.clamp(BOTTOM_MIN, max)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorKind {
    VsCode,
    Cursor,
    Antigravity,
    Zed,
}

impl EditorKind {
    pub fn label(&self) -> &'static str {
        match self {
            EditorKind::VsCode => "VS Code",
            EditorKind::Cursor => "Cursor",
            EditorKind::Antigravity => "Antigravity",
            EditorKind::Zed => "Zed",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportSource {
    pub kind: EditorKind,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportedPrefs {
    pub appearance: Option<Appearance>,
    pub theme_hint: Option<String>,
    pub font_size: Option<f32>,
}

/// Editors found on this machine whose settings file exists and parses.
pub fn find_sources(appdata: &Path, home: &Path) -> Vec<ImportSource> {
    let mut candidates = vec![
        (EditorKind::VsCode, appdata.join("Code").join("User").join("settings.json")),
        (EditorKind::Cursor, appdata.join("Cursor").join("User").join("settings.json")),
        (EditorKind::Antigravity, appdata.join("Antigravity").join("User").join("settings.json")),
    ];
    let zed = appdata.join("Zed").join("settings.json");
    let zed = if zed.exists() { zed } else { home.join(".config").join("zed").join("settings.json") };
    candidates.push((EditorKind::Zed, zed));
    candidates
        .into_iter()
        .filter(|(kind, path)| std::fs::read_to_string(path).ok().and_then(|t| read_prefs(*kind, &t)).is_some())
        .map(|(kind, path)| ImportSource { kind, path })
        .collect()
}

fn appearance_from_name(name: &str) -> Appearance {
    if name.to_lowercase().contains("light") {
        Appearance::Light
    } else {
        Appearance::Dark
    }
}

/// `None` when the text is not valid JSON5 (JSONC with comments and trailing commas parses).
pub fn read_prefs(kind: EditorKind, text: &str) -> Option<ImportedPrefs> {
    let v: Value = json5::from_str(text).ok()?;
    let obj = v.as_object()?;
    let num = |k: &str| obj.get(k).and_then(Value::as_f64).map(|n| n as f32);
    let mut p = ImportedPrefs::default();
    match kind {
        EditorKind::Zed => {
            p.font_size = num("buffer_font_size");
            match obj.get("theme") {
                Some(Value::String(name)) => {
                    p.appearance = Some(appearance_from_name(name));
                    p.theme_hint = Some(name.clone());
                }
                Some(Value::Object(t)) => {
                    let mode = t.get("mode").and_then(Value::as_str).unwrap_or("system");
                    let pick = |k: &str| t.get(k).and_then(Value::as_str).map(str::to_string);
                    match mode {
                        "light" => {
                            p.appearance = Some(Appearance::Light);
                            p.theme_hint = pick("light");
                        }
                        "dark" => {
                            p.appearance = Some(Appearance::Dark);
                            p.theme_hint = pick("dark");
                        }
                        _ => p.appearance = Some(Appearance::System),
                    }
                }
                _ => {}
            }
        }
        _ => {
            p.font_size = num("editor.fontSize");
            if let Some(name) = obj.get("workbench.colorTheme").and_then(Value::as_str) {
                p.appearance = Some(appearance_from_name(name));
                p.theme_hint = Some(name.to_string());
            }
        }
    }
    Some(p)
}

fn normalize(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, ' ' | '-' | '_')).flat_map(char::to_lowercase).collect()
}

/// Exact normalized match first; otherwise the longest available name contained in (or containing) the hint.
pub fn match_theme(hint: &str, available: &[String]) -> Option<String> {
    let h = normalize(hint);
    if h.is_empty() {
        return None;
    }
    if let Some(a) = available.iter().find(|a| normalize(a) == h) {
        return Some(a.clone());
    }
    available
        .iter()
        .filter(|a| {
            let n = normalize(a);
            !n.is_empty() && (h.contains(&n) || n.contains(&h))
        })
        .max_by_key(|a| normalize(a).len())
        .cloned()
}
