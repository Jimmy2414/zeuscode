use std::path::{Path, PathBuf};

use crate::servers::ToolPaths;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LanguageId {
    Arduino,
    JavaScript,
    TypeScript,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerSpec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
}

pub fn language_for(path: &Path) -> Option<LanguageId> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "ino" | "cpp" | "c" | "h" | "hpp" => Some(LanguageId::Arduino),
        "js" | "mjs" | "cjs" | "jsx" => Some(LanguageId::JavaScript),
        "ts" | "tsx" | "mts" | "cts" => Some(LanguageId::TypeScript),
        _ => None,
    }
}

/// The server for a language, or `None` when it is not installed.
/// `.ino` goes through `arduino-language-server` (it maps .ino ↔ .ino.cpp and runs clangd).
/// JavaScript and TypeScript share `typescript-language-server`.
pub fn spec_for(lang: LanguageId, project_dir: &Path, fqbn: Option<&str>, tools: &ToolPaths) -> Option<ServerSpec> {
    let s = |p: &Path| p.to_string_lossy().into_owned();
    match lang {
        LanguageId::Arduino => Some(ServerSpec {
            program: s(tools.arduino_language_server.as_deref()?),
            args: vec![
                "-cli".into(),
                s(&tools.arduino_cli),
                "-cli-config".into(),
                s(&tools.arduino_cli_config),
                "-clangd".into(),
                s(tools.clangd.as_deref()?),
                "-fqbn".into(),
                fqbn.unwrap_or("arduino:avr:uno").into(),
            ],
            cwd: Some(project_dir.to_path_buf()),
        }),
        LanguageId::JavaScript | LanguageId::TypeScript => Some(ServerSpec {
            program: s(tools.ts_server.as_deref()?),
            args: vec!["--stdio".into()],
            cwd: Some(project_dir.to_path_buf()),
        }),
    }
}

/// TypeScript/JavaScript start on the first keystroke, not when the file opens: tsserver takes
/// ~400 MB and reading code needs none of it. Arduino (lighter, and errors matter before upload) starts on open.
pub fn starts_lazily(lang: LanguageId) -> bool {
    !matches!(lang, LanguageId::Arduino)
}
