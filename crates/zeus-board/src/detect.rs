use serde::Deserialize;
use zeus_core::CommandRunner;

use crate::{args, BoardError};

const CH340_VID: u16 = 0x1A86;
const CH340_PID: u16 = 0x7523;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedPort {
    pub address: String,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub fqbn: Option<String>,
    pub board_name: Option<String>,
}

impl DetectedPort {
    pub fn is_ch340(&self) -> bool {
        self.vid == Some(CH340_VID) && self.pid == Some(CH340_PID)
    }
}

#[derive(Debug)]
pub enum PortChoice {
    None,
    One(DetectedPort),
    Many(Vec<DetectedPort>),
}

#[derive(Deserialize)]
struct BoardList {
    #[serde(default)]
    detected_ports: Vec<RawDetected>,
}

#[derive(Deserialize)]
struct RawDetected {
    #[serde(default)]
    matching_boards: Vec<RawBoard>,
    port: RawPort,
}

#[derive(Deserialize)]
struct RawBoard {
    name: Option<String>,
    fqbn: Option<String>,
}

#[derive(Deserialize)]
struct RawPort {
    address: String,
    protocol: String,
    #[serde(default)]
    properties: std::collections::HashMap<String, String>,
}

fn hex_u16(s: Option<&String>) -> Option<u16> {
    let s = s?.trim();
    let s = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    u16::from_str_radix(s, 16).ok()
}

/// Serial ports that look like a board: a recognized board or a USB device (vid/pid).
pub fn list_ports(runner: &dyn CommandRunner) -> Result<Vec<DetectedPort>, BoardError> {
    let out = runner.run("arduino-cli", &args(&["board", "list", "--format", "json"]), None)?;
    if out.status != 0 {
        return Err(BoardError::Parse(out.stderr));
    }
    let list: BoardList = serde_json::from_str(&out.stdout).map_err(|e| BoardError::Parse(e.to_string()))?;
    Ok(list
        .detected_ports
        .into_iter()
        .filter(|d| d.port.protocol == "serial")
        .map(|d| {
            let board = d.matching_boards.into_iter().next();
            DetectedPort {
                vid: hex_u16(d.port.properties.get("vid")),
                pid: hex_u16(d.port.properties.get("pid")),
                address: d.port.address,
                fqbn: board.as_ref().and_then(|b| b.fqbn.clone()),
                board_name: board.and_then(|b| b.name),
            }
        })
        .filter(|p| p.fqbn.is_some() || p.vid.is_some())
        .collect())
}

pub fn choose_port(mut ports: Vec<DetectedPort>) -> PortChoice {
    match ports.len() {
        0 => PortChoice::None,
        1 => PortChoice::One(ports.remove(0)),
        _ => PortChoice::Many(ports),
    }
}

/// The detected FQBN; an unrecognized CH340 clone is assumed to be a Nano.
pub fn default_fqbn(p: &DetectedPort) -> Option<String> {
    p.fqbn.clone().or_else(|| p.is_ch340().then(|| "arduino:avr:nano".to_string()))
}
