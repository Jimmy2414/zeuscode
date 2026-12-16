use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Per-project board choice, stored in `<sketch>\.zeuscode\board.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectPrefs {
    pub fqbn: Option<String>,
    pub port: Option<String>,
}

fn file(dir: &Path) -> PathBuf {
    dir.join(".zeuscode").join("board.toml")
}

impl ProjectPrefs {
    pub fn load(dir: &Path) -> ProjectPrefs {
        std::fs::read_to_string(file(dir))
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        let path = file(dir);
        std::fs::create_dir_all(path.parent().unwrap())?;
        let text = toml::to_string(self).map_err(std::io::Error::other)?;
        std::fs::write(path, text)
    }
}
