//! Integrated terminal: a shell on a pseudo console (ConPTY) and helpers to draw it.
mod keys;
mod session;
mod shell;
mod style;

pub use keys::{copy_intent, fit, is_text_input, key_to_bytes, paste_bytes, ClipAction};
pub use session::{Palette, SelKind, Snapshot, TerminalSession};
pub use shell::{find_shell, Shell};
pub use style::{runs, Cell, CellStyle, Rgb};
