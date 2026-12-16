//! ZeusCode app: text shown in the window, independent of the UI toolkit.
pub mod model;
pub mod components_install;
pub mod ui;

use zeus_board::{BoardError, DetectedPort, PortChoice};
use zeus_core::{t, Lang};

pub fn window_title(_lang: Lang) -> String {
    format!("ZeusCode {}", env!("CARGO_PKG_VERSION"))
}

fn port_label(p: &DetectedPort, lang: Lang) -> String {
    let name = match (&p.board_name, p.is_ch340()) {
        (Some(n), _) => n.clone(),
        (None, true) => t(lang, "board.clone_nano"),
        (None, false) => t(lang, "board.unknown"),
    };
    format!("{name} · {}", p.address)
}

/// The board area of the bottom bar.
pub fn bottom_bar_text(choice: &PortChoice, lang: Lang) -> String {
    match choice {
        PortChoice::None => t(lang, "board.none"),
        PortChoice::One(p) => port_label(p, lang),
        PortChoice::Many(_) => t(lang, "board.many"),
    }
}

/// The board area, or the reason boards can't be listed (a missing tool is not "no board").
pub fn board_status_text(result: &Result<PortChoice, BoardError>, lang: Lang) -> String {
    match result {
        Ok(choice) => bottom_bar_text(choice, lang),
        Err(e) => e.message(lang),
    }
}
