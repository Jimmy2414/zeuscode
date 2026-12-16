use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rgb(pub u8, pub u8, pub u8);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CellStyle {
    pub fg: Rgb,
    pub bg: Rgb,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
}

/// One grid cell. A wide character (emoji, CJK) takes two cells: the second is a spacer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub wide_spacer: bool,
    pub style: CellStyle,
}

/// A row as text plus style runs (byte ranges), merging neighbours with the same style.
pub fn runs(cells: &[Cell]) -> (String, Vec<(Range<usize>, CellStyle)>) {
    let mut text = String::new();
    let mut out: Vec<(Range<usize>, CellStyle)> = Vec::new();
    for c in cells.iter().filter(|c| !c.wide_spacer) {
        let start = text.len();
        text.push(c.ch);
        match out.last_mut() {
            Some((r, s)) if *s == c.style => r.end = text.len(),
            _ => out.push((start..text.len(), c.style)),
        }
    }
    (text, out)
}
