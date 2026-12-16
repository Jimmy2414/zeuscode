//! Where ZeusCode keeps its files, per system. Windows: %APPDATA% (settings, chats) and
//! %LOCALAPPDATA% (tools, logs). macOS: ~/Library/Application Support for both.
//! Linux: $XDG_CONFIG_HOME (~/.config) and $XDG_DATA_HOME (~/.local/share).
use std::path::PathBuf;

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The user's home folder.
pub fn home() -> PathBuf {
    env_dir("USERPROFILE").or_else(|| env_dir("HOME")).unwrap_or_else(std::env::temp_dir)
}

/// Roaming settings: %APPDATA% on Windows.
pub fn config_base() -> PathBuf {
    if cfg!(windows) {
        return env_dir("APPDATA").unwrap_or_else(|| home().join("AppData").join("Roaming"));
    }
    if cfg!(target_os = "macos") {
        return home().join("Library").join("Application Support");
    }
    env_dir("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config"))
}

/// Local data (downloaded tools, logs): %LOCALAPPDATA% on Windows.
pub fn data_base() -> PathBuf {
    if cfg!(windows) {
        return env_dir("LOCALAPPDATA").unwrap_or_else(|| home().join("AppData").join("Local"));
    }
    if cfg!(target_os = "macos") {
        return home().join("Library").join("Application Support");
    }
    env_dir("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local").join("share"))
}
