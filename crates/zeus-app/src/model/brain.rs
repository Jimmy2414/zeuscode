//! 🧠 Cerebro: the user's knowledge vault (Obsidian). ZeusCode finds the note of the open project in
//! `<vault>\03 - Proyectos` and shows its "Estado actual". It only reads; Claude writes.
use std::path::{Path, PathBuf};

/// The vault: `ZEUS_BRAIN_DIR`, else `C:\Personal` when it exists.
pub fn vault_dir() -> Option<PathBuf> {
    std::env::var_os("ZEUS_BRAIN_DIR").map(PathBuf::from).or_else(|| Some(PathBuf::from(r"C:\Personal"))).filter(|p| p.join("03 - Proyectos").is_dir())
}

/// Lowercase words without accents: "Barberías" → ["barberias"].
fn words(s: &str) -> Vec<String> {
    let plain: String = s
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'Á' => 'a',
            'é' | 'É' => 'e',
            'í' | 'Í' => 'i',
            'ó' | 'Ó' => 'o',
            'ú' | 'ü' | 'Ú' => 'u',
            'ñ' | 'Ñ' => 'n',
            c => c,
        })
        .collect::<String>()
        .to_lowercase();
    plain.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() >= 3).map(str::to_string).collect()
}

/// Words every kind of project uses: they say nothing about which project it is.
const GENERIC: &[&str] = &["app", "apps", "web", "api", "front", "frontend", "back", "backend", "src", "the", "new", "nuevo", "proyecto", "project", "test", "demo", "main", "copia", "copy"];

/// The note whose name best matches the folder's distinctive words: an exact word counts more than
/// a shared beginning (5+ letters), longer words more than short ones. Generic words ("app",
/// "web"…) never count, so `acme_ssr_app` finds Acme and not another "App" project.
pub fn find_project_note(notes: &[PathBuf], folder: &str) -> Option<PathBuf> {
    let want: Vec<String> = words(folder).into_iter().filter(|w| !GENERIC.contains(&w.as_str())).collect();
    notes
        .iter()
        .filter_map(|n| {
            let name = words(&n.file_stem()?.to_string_lossy());
            let score: usize = want
                .iter()
                .map(|w| {
                    if name.iter().any(|x| x == w) {
                        10 + w.len()
                    } else if w.len() >= 5 && name.iter().any(|x| x.len() >= 5 && (x.starts_with(w.as_str()) || w.starts_with(x.as_str()))) {
                        5 + w.len()
                    } else {
                        0
                    }
                })
                .sum();
            (score > 0).then_some((score, n))
        })
        .max_by_key(|(s, _)| *s)
        .map(|(_, n)| n.clone())
}

/// The last `n` bullets of the "## Estado actual" section.
pub fn current_state(text: &str, n: usize) -> Vec<String> {
    let mut inside = false;
    let mut out = Vec::new();
    for line in text.lines() {
        if line.starts_with("## ") {
            inside = line.trim_start_matches('#').trim().eq_ignore_ascii_case("estado actual");
            continue;
        }
        if inside {
            if let Some(b) = line.trim_start().strip_prefix("- ") {
                out.push(b.replace("**", "").replace('`', "").replace("[[", "").replace("]]", "").trim().to_string());
            }
        }
    }
    let skip = out.len().saturating_sub(n);
    out.split_off(skip)
}

/// Every note in `<vault>\03 - Proyectos`.
pub fn project_notes(vault: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(vault.join("03 - Proyectos"))
        .map(|r| r.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "md")).collect())
        .unwrap_or_default()
}
