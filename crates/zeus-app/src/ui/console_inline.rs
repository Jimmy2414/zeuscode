//! Draws the inline `console.log` values (like Quokka) at the end of each line, through the editor's
//! inlay hints: muted text after the line, `✖` for errors and `⚠` for warnings.

use std::cell::RefCell;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;

use anyhow::Result;
use gpui_kit::component::input::{InlayHintProvider, Rope, RopeExt as _};
use gpui_kit::*;
use lsp_types::{InlayHint, InlayHintLabel, Position};

use crate::model::console_log::LogStore;

/// What the editor shows: the logs, and which file the editor has open right now.
#[derive(Clone, Default)]
pub struct ConsoleShared {
    pub store: Rc<RefCell<LogStore>>,
    pub active: Rc<RefCell<Option<PathBuf>>>,
    /// 2-D: why a line fails (file, 1-based line, text), shown as "🐞 …" after that line.
    pub bug: Rc<RefCell<Option<(PathBuf, u32, String)>>>,
}

pub struct ConsoleInlays(pub ConsoleShared);

impl InlayHintProvider for ConsoleInlays {
    fn inlay_hints(&self, text: &Rope, _range: Range<usize>, _window: &mut Window, _cx: &mut App) -> Task<Result<Vec<InlayHint>>> {
        let Some(file) = self.0.active.borrow().clone() else { return Task::ready(Ok(Vec::new())) };
        let lines = text.lines_len();
        let bug = self.0.bug.borrow().clone().filter(|(p, n, _)| p.to_string_lossy().eq_ignore_ascii_case(&file.to_string_lossy()) && *n as usize >= 1 && *n as usize <= lines);
        let mut hints: Vec<InlayHint> = self
            .0
            .store
            .borrow()
            .for_file(&file)
            .into_iter()
            .filter(|(n, _, _)| (*n as usize) >= 1 && (*n as usize) <= lines)
            .map(|(n, label, _)| {
                let row = n - 1;
                let line = text.slice_line(row as usize).to_string();
                let line = line.trim_end_matches(['\n', '\r']);
                InlayHint {
                    position: Position { line: row, character: line.encode_utf16().count() as u32 },
                    label: InlayHintLabel::String(format!("  {label}")),
                    kind: None,
                    text_edits: None,
                    tooltip: None,
                    padding_left: None,
                    padding_right: None,
                    data: None,
                }
            })
            .collect();
        if let Some((_, n, why)) = bug {
            let row = n - 1;
            let line = text.slice_line(row as usize).to_string();
            let line = line.trim_end_matches(['\n', '\r']);
            hints.push(InlayHint {
                position: Position { line: row, character: line.encode_utf16().count() as u32 },
                label: InlayHintLabel::String(format!("  🐞 {why}")),
                kind: None,
                text_edits: None,
                tooltip: None,
                padding_left: None,
                padding_right: None,
                data: None,
            });
        }
        Task::ready(Ok(hints))
    }
}
