/// Bytes a VT terminal expects for a key press. `key` is GPUI's key name, `key_char` the text it types.
/// `None` for keys that send nothing (lone modifiers).
pub fn key_to_bytes(key: &str, ctrl: bool, alt: bool, shift: bool, key_char: Option<&str>, app_cursor: bool) -> Option<Vec<u8>> {
    let arrow = |c: u8| if app_cursor { vec![0x1b, b'O', c] } else { vec![0x1b, b'[', c] };
    let fixed: Option<Vec<u8>> = match key {
        "enter" => Some(b"\r".to_vec()),
        "backspace" => Some(if ctrl { vec![0x08] } else { vec![0x7f] }),
        "tab" => Some(if shift { b"\x1b[Z".to_vec() } else { b"\t".to_vec() }),
        "escape" => Some(vec![0x1b]),
        "up" => Some(arrow(b'A')),
        "down" => Some(arrow(b'B')),
        "right" => Some(arrow(b'C')),
        "left" => Some(arrow(b'D')),
        "home" => Some(b"\x1b[H".to_vec()),
        "end" => Some(b"\x1b[F".to_vec()),
        "insert" => Some(b"\x1b[2~".to_vec()),
        "delete" => Some(b"\x1b[3~".to_vec()),
        "pageup" => Some(b"\x1b[5~".to_vec()),
        "pagedown" => Some(b"\x1b[6~".to_vec()),
        _ => None,
    };
    if let Some(mut b) = fixed {
        if alt {
            b.insert(0, 0x1b);
        }
        return Some(b);
    }
    if ctrl {
        let mut chars = key.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            let byte = match c.to_ascii_lowercase() {
                c @ 'a'..='z' => Some(c as u8 & 0x1f),
                ' ' | '@' | '2' => Some(0),
                '[' => Some(0x1b),
                '\\' => Some(0x1c),
                ']' => Some(0x1d),
                _ => None,
            };
            if let Some(b) = byte {
                return Some(if alt { vec![0x1b, b] } else { vec![b] });
            }
        }
        if key == "space" {
            return Some(vec![0]);
        }
    }
    let text = key_char.filter(|t| !t.is_empty()).or(if key == "space" { Some(" ") } else { None })?;
    let mut b = text.as_bytes().to_vec();
    if alt {
        b.insert(0, 0x1b);
    }
    Some(b)
}

/// Columns and rows that fit in a panel of the given size (at least 2×1).
pub fn fit(width_px: f32, height_px: f32, cell_w: f32, cell_h: f32) -> (u16, u16) {
    let cols = (width_px / cell_w.max(1.0)).floor().clamp(2.0, u16::MAX as f32) as u16;
    let rows = (height_px / cell_h.max(1.0)).floor().clamp(1.0, u16::MAX as f32) as u16;
    (cols, rows)
}

/// Whether a key press types text (sent through the text input path) rather than a shortcut.
/// AltGr arrives as Ctrl+Alt, and Spanish layouts type `@ \ | # { [` with it.
pub fn is_text_input(ctrl: bool, alt: bool, key_char: Option<&str>) -> bool {
    let printable = key_char.is_some_and(|c| !c.is_empty() && !c.chars().any(char::is_control));
    printable && ctrl == alt
}

/// What a Ctrl shortcut does with the clipboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipAction {
    Copy,
    Paste,
}

/// Ctrl+Shift+C copies; Ctrl+C copies only when there is a selection (otherwise it stops the program,
/// like Windows Terminal); Ctrl+V and Ctrl+Shift+V paste.
pub fn copy_intent(ctrl: bool, shift: bool, key: &str, has_selection: bool) -> Option<ClipAction> {
    if !ctrl {
        return None;
    }
    match key {
        "c" if shift || has_selection => Some(ClipAction::Copy),
        "v" => Some(ClipAction::Paste),
        _ => None,
    }
}

/// Bytes to send for pasted text: newlines as Enter, ESC removed (pasted text must never end
/// bracketed-paste mode early and run as typed keys), wrapped in ESC[200~ … ESC[201~ when the program asked.
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let clean = text.replace("\r\n", "\r").replace('\n', "\r").replace('\x1b', "");
    if bracketed {
        format!("\x1b[200~{clean}\x1b[201~").into_bytes()
    } else {
        clean.into_bytes()
    }
}
