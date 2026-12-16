use std::path::Path;

use crate::arduino_cli_config;

/// Arguments for `arduino-cli` to open the serial monitor with ZeusCode's config.
/// The long-running process is owned by the UI.
pub fn monitor_command(port: &str, baud: u32, data_dir: &Path) -> Vec<String> {
    vec![
        "monitor".into(),
        "-p".into(),
        port.into(),
        "--config".into(),
        format!("baudrate={baud}"),
        "--config-file".into(),
        arduino_cli_config(data_dir).to_string_lossy().into_owned(),
    ]
}
