//! Where the language servers live on this machine.
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolPaths {
    pub arduino_cli: PathBuf,
    pub arduino_cli_config: PathBuf,
    pub arduino_language_server: Option<PathBuf>,
    pub clangd: Option<PathBuf>,
    pub ts_server: Option<PathBuf>,
}

fn first(tool_dirs: &[PathBuf], rel: &str) -> Option<PathBuf> {
    tool_dirs.iter().map(|d| d.join(rel)).find(|p| p.is_file())
}

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH")
        .and_then(|p| std::env::split_paths(&p).map(|d| d.join(name)).find(|p| p.is_file()))
}

/// Looks in `tool_dirs` in order (ZeusCode's own tools first, then the Arduino IDE's).
pub fn find_tools(tool_dirs: &[PathBuf], data_dir: &Path) -> ToolPaths {
    ToolPaths {
        arduino_cli: first(tool_dirs, "arduino-cli.exe").unwrap_or_else(|| PathBuf::from("arduino-cli")),
        arduino_cli_config: zeus_board::arduino_cli_config(data_dir),
        arduino_language_server: first(tool_dirs, "arduino-language-server.exe"),
        clangd: first(tool_dirs, "clangd.exe"),
        ts_server: first(tool_dirs, r"ts\node_modules\.bin\typescript-language-server.cmd")
            .or_else(|| on_path("typescript-language-server.cmd")),
    }
}
