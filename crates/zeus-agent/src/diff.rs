//! Line diff for showing proposed edits.

use similar::{ChangeTag, TextDiff};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Same,
    Removed,
    Added,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    pub text: String,
}

/// Line diff; `old = None` means a new file (every line is added).
pub fn diff_lines(old: Option<&str>, new: &str) -> Vec<DiffLine> {
    TextDiff::from_lines(old.unwrap_or(""), new)
        .iter_all_changes()
        .map(|c| DiffLine {
            kind: match c.tag() {
                ChangeTag::Equal => LineKind::Same,
                ChangeTag::Delete => LineKind::Removed,
                ChangeTag::Insert => LineKind::Added,
            },
            text: c.value().trim_end_matches(['\n', '\r']).to_string(),
        })
        .collect()
}

/// Keeps changed lines plus `context` unchanged lines around them; `None` marks a hidden run ("…").
pub fn compact(lines: &[DiffLine], context: usize) -> Vec<Option<DiffLine>> {
    let n = lines.len();
    let mut keep = vec![false; n];
    for (i, l) in lines.iter().enumerate() {
        if l.kind != LineKind::Same {
            let from = i.saturating_sub(context);
            let to = (i + context + 1).min(n);
            keep[from..to].iter_mut().for_each(|k| *k = true);
        }
    }
    let mut out = Vec::new();
    let mut gap = false;
    for (l, k) in lines.iter().zip(keep) {
        if k {
            out.push(Some(l.clone()));
            gap = false;
        } else if !gap {
            out.push(None);
            gap = true;
        }
    }
    out
}
