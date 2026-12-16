//! 📐 Best practices of the open project, as a visible checklist (read-only checks on its files).
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Practice {
    /// Locale key of the item's text.
    pub key: &'static str,
    pub ok: bool,
}

fn has_dep(pkg: &serde_json::Value, names: &[&str]) -> bool {
    names.iter().any(|n| pkg["devDependencies"].get(*n).is_some() || pkg["dependencies"].get(*n).is_some())
}

pub fn checklist(root: &Path) -> Vec<Practice> {
    let pkg: serde_json::Value = std::fs::read_to_string(root.join("package.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let gitignore = std::fs::read_to_string(root.join(".gitignore")).unwrap_or_default();
    let ignores_env = gitignore.lines().any(|l| matches!(l.trim(), ".env" | ".env*" | ".env.*" | "*.env" | ".env.local"));
    let has_env = std::fs::read_dir(root).map(|r| r.flatten().any(|e| e.file_name().to_string_lossy().starts_with(".env") && e.file_name() != ".env.example")).unwrap_or(false);
    let exists_any = |names: &[&str]| names.iter().any(|n| root.join(n).exists());
    vec![
        Practice { key: "practices.no_env_leak", ok: !has_env || ignores_env },
        Practice { key: "practices.linter", ok: has_dep(&pkg, &["eslint", "@biomejs/biome"]) || exists_any(&["eslint.config.mjs", ".eslintrc.json", "biome.json"]) },
        Practice { key: "practices.formatter", ok: has_dep(&pkg, &["prettier", "@biomejs/biome"]) || exists_any(&[".prettierrc", ".prettierrc.json", "biome.json"]) },
        Practice { key: "practices.tests", ok: has_dep(&pkg, &["vitest", "jest", "@playwright/test"]) },
        Practice { key: "practices.readme", ok: exists_any(&["README.md", "readme.md"]) },
        Practice { key: "practices.env_example", ok: exists_any(&[".env.example"]) || !has_env },
        Practice { key: "practices.ci", ok: root.join(".github").join("workflows").is_dir() },
    ]
}
