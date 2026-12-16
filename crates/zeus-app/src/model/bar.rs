//! What the bottom bar offers depends on the project: board tools only for sketches.

use crate::model::files::ProjectKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarKind {
    /// Arduino / Pico: ▶ Compilar y subir, board, serial monitor, baud.
    Board,
    /// JS/TS: ▶ Ejecutar with the package.json scripts.
    Node,
    /// Nothing to run.
    Plain,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarLayout {
    pub kind: BarKind,
    pub show_run: bool,
    pub show_board: bool,
    pub show_serial: bool,
    pub run_key: &'static str,
    pub scripts: Vec<String>,
}

/// `js_file_open`: the active tab is a .js/.ts file (runs with node even outside a package).
pub fn bar_layout(kind: ProjectKind, js_file_open: bool, scripts: Vec<String>) -> BarLayout {
    let kind = match kind {
        ProjectKind::Sketch => BarKind::Board,
        ProjectKind::Node => BarKind::Node,
        ProjectKind::Other if js_file_open => BarKind::Node,
        ProjectKind::Other => BarKind::Plain,
    };
    BarLayout {
        kind,
        show_run: kind != BarKind::Plain,
        show_board: kind == BarKind::Board,
        show_serial: kind == BarKind::Board,
        run_key: if kind == BarKind::Board { "run.button" } else { "run.execute" },
        scripts: if kind == BarKind::Node { scripts } else { Vec::new() },
    }
}

/// Script names of a package.json: `dev`, then `start`, then the rest alphabetically.
pub fn package_scripts(package_json: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(package_json) else { return Vec::new() };
    let Some(obj) = v.get("scripts").and_then(|s| s.as_object()) else { return Vec::new() };
    let mut names: Vec<String> = obj.keys().cloned().collect();
    let rank = |n: &str| match n {
        "dev" => 0,
        "start" => 1,
        _ => 2,
    };
    names.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.cmp(b)));
    names
}

/// The local address a dev server printed (Next, Vite, most others).
pub fn dev_url(line: &str) -> Option<String> {
    for host in ["http://localhost:", "http://127.0.0.1:"] {
        if let Some(i) = line.find(host) {
            let rest = &line[i + host.len()..];
            let port: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !port.is_empty() {
                return Some(format!("{host}{port}"));
            }
        }
    }
    None
}
