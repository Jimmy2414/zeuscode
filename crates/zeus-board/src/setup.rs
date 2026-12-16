use serde::Deserialize;
use std::path::{Path, PathBuf};
use zeus_core::CommandRunner;

use crate::BoardError;

pub const RP2040_INDEX_URL: &str =
    "https://github.com/earlephilhower/arduino-pico/releases/download/global/package_rp2040_index.json";

const CORES: [&str; 2] = ["arduino:avr", "rp2040:rp2040"];

pub fn arduino_cli_config(data_dir: &Path) -> PathBuf {
    data_dir.join("arduino-cli.yaml")
}

fn yaml_str(p: &Path) -> String {
    format!("'{}'", p.to_string_lossy().replace('\'', "''"))
}

/// Writes an arduino-cli config that keeps everything inside `data_dir` (no admin needed).
pub fn write_config(data_dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let yaml = format!(
        "board_manager:\n  additional_urls:\n    - {url}\ndirectories:\n  data: {data}\n  downloads: {downloads}\n  user: {user}\n",
        url = RP2040_INDEX_URL,
        data = yaml_str(&data_dir.join("arduino15")),
        downloads = yaml_str(&data_dir.join("arduino15").join("staging")),
        user = yaml_str(&data_dir.join("sketchbook")),
    );
    std::fs::write(arduino_cli_config(data_dir), yaml)
}

#[derive(Deserialize)]
struct CoreList {
    #[serde(default)]
    platforms: Vec<Platform>,
}

#[derive(Deserialize)]
struct Platform {
    id: String,
}

fn cli(runner: &dyn CommandRunner, data_dir: &Path, args: &[&str]) -> Result<String, BoardError> {
    let mut a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    a.push("--config-file".into());
    a.push(arduino_cli_config(data_dir).to_string_lossy().into_owned());
    let out = runner.run("arduino-cli", &a, None)?;
    if out.status != 0 {
        return Err(BoardError::Setup(out.stderr));
    }
    Ok(out.stdout)
}

/// Installs the AVR and RP2040 cores if they are missing.
pub fn ensure_cores(runner: &dyn CommandRunner, data_dir: &Path) -> Result<(), BoardError> {
    if !arduino_cli_config(data_dir).is_file() {
        write_config(data_dir).map_err(|e| BoardError::Setup(e.to_string()))?;
    }
    let json = cli(runner, data_dir, &["core", "list", "--format", "json"])?;
    let list: CoreList = serde_json::from_str(&json).map_err(|e| BoardError::Parse(e.to_string()))?;
    let missing: Vec<&str> = CORES.into_iter().filter(|c| !list.platforms.iter().any(|p| p.id == *c)).collect();
    if missing.is_empty() {
        return Ok(());
    }
    cli(runner, data_dir, &["core", "update-index"])?;
    for core in missing {
        cli(runner, data_dir, &["core", "install", core])?;
    }
    Ok(())
}

/// Wraps a runner so every `arduino-cli` call uses ZeusCode's own config (and data folders).
pub struct ArduinoCli<'a> {
    inner: &'a dyn CommandRunner,
    config: String,
}

impl<'a> ArduinoCli<'a> {
    pub fn new(inner: &'a dyn CommandRunner, data_dir: &Path) -> Self {
        Self { inner, config: arduino_cli_config(data_dir).to_string_lossy().into_owned() }
    }
}

impl CommandRunner for ArduinoCli<'_> {
    fn run(&self, program: &str, args: &[String], cwd: Option<&Path>) -> Result<zeus_core::CmdOutput, zeus_core::ToolError> {
        if program != "arduino-cli" || args.iter().any(|a| a == "--config-file") {
            return self.inner.run(program, args, cwd);
        }
        let mut a = args.to_vec();
        a.push("--config-file".into());
        a.push(self.config.clone());
        self.inner.run(program, &a, cwd)
    }
}
