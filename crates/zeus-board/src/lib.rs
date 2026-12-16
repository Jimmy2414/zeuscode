//! Arduino and Raspberry Pi Pico boards through `arduino-cli`.
mod compile;
mod detect;
mod error;
mod gcc_errors;
mod monitor;
mod project_prefs;
mod setup;
mod upload;

pub use detect::{choose_port, default_fqbn, list_ports, DetectedPort, PortChoice};
pub use compile::{build_dir, check_sketch_layout, compile, generate_compile_db};
pub use error::BoardError;
pub use gcc_errors::parse_gcc_errors;
pub use monitor::monitor_command;
pub use project_prefs::ProjectPrefs;
pub use setup::{arduino_cli_config, ArduinoCli, ensure_cores, write_config, RP2040_INDEX_URL};
pub use upload::{compile_and_upload, upload, UploadOutcome};

pub(crate) fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}
