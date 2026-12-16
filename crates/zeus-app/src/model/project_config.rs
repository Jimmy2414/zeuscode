//! Settings of one project that do not belong in its repo: the Linear team/project to show and the
//! plans folder. Kept in `%APPDATA%\ZeusCode\projects\<hash>.json`.
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectConfig {
    /// Linear team id to list issues from (None = every team).
    #[serde(default)]
    pub linear_team: Option<String>,
    /// Linear project id (None = the whole team).
    #[serde(default)]
    pub linear_project: Option<String>,
    /// Hide the issues in review (shown by default: they are the ones with an open PR).
    #[serde(default)]
    pub linear_hide_review: bool,
    /// The whole team's issues, not only mine.
    #[serde(default)]
    pub linear_everyone: bool,
    /// Plans folder, relative to the project (None = found automatically).
    #[serde(default)]
    pub plans_dir: Option<String>,
}

fn file(dir: &Path, project: &Path) -> PathBuf {
    let index = crate::model::chats::index_path(dir, project);
    dir.join("projects").join(index.file_name().unwrap_or_default())
}

impl ProjectConfig {
    pub fn load(dir: &Path, project: &Path) -> ProjectConfig {
        std::fs::read_to_string(file(dir, project)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path, project: &Path) -> std::io::Result<()> {
        let f = file(dir, project);
        if let Some(p) = f.parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::write(f, serde_json::to_string_pretty(self).map_err(std::io::Error::other)?)
    }
}

/// Where the project's plans are: the chosen folder if it exists, else the first of the usual
/// places that has `.md` files.
pub fn find_plans_dir(root: &Path, chosen: Option<&str>) -> Option<PathBuf> {
    if let Some(c) = chosen.filter(|c| root.join(c).is_dir()) {
        return Some(PathBuf::from(c));
    }
    ["docs/superpowers/plans", "docs/plans", "plans", ".claude/plans", "docs/plan"]
        .iter()
        .map(PathBuf::from)
        .find(|p| std::fs::read_dir(root.join(p)).is_ok_and(|r| r.flatten().any(|e| e.path().extension().is_some_and(|x| x == "md"))))
}
