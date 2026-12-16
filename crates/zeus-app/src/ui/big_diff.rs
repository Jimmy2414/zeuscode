//! "Ver en grande": a permission's whole change in the center, with block-by-block navigation
//! (↑/↓, k/j) and the same Aceptar / Rechazar as the card. Esc closes it without answering.
use std::ops::Range;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use zeus_agent::diff::{diff_lines, DiffLine, LineKind};
use zeus_agent::types::FileDiff;
use zeus_core::{t, tf, Lang};

const LANG: Lang = Lang::Es;
/// More rows than this are cut (a huge generated file would make the view slow).
const MAX_ROWS: usize = 6000;

/// The blocks of a diff: runs of added/removed lines, separated by at least one unchanged line.
pub fn hunks(lines: &[DiffLine]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, l) in lines.iter().enumerate() {
        match (l.kind == LineKind::Same, start) {
            (false, None) => start = Some(i),
            (true, Some(s)) => {
                out.push(s..i);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push(s..lines.len());
    }
    out
}

pub enum BigDiffEvent {
    /// `option_id: None` is Rechazar.
    Answer { chat_id: String, tool_id: String, option_id: Option<String> },
    Close,
}

impl EventEmitter<BigDiffEvent> for BigDiff {}

enum Row {
    File(String),
    Line { num: Option<usize>, line: DiffLine },
    Cut,
}

pub struct BigDiff {
    chat_id: String,
    tool_id: String,
    /// "allow once", the only thing Aceptar sends; `None` hides Aceptar.
    accept: Option<String>,
    rows: Vec<Row>,
    /// Row index where each block starts.
    blocks: Vec<usize>,
    current: usize,
    scroll: ScrollHandle,
    focus: FocusHandle,
    /// "Ver cambios" of a chat's copy: nothing to answer, only read.
    read_only: bool,
}

fn file_name(d: &FileDiff) -> String {
    d.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| d.path.to_string_lossy().into_owned())
}

impl BigDiff {
    pub fn new(chat_id: String, tool_id: String, diffs: &[FileDiff], accept: Option<String>, cx: &mut Context<Self>) -> Self {
        let mut rows = Vec::new();
        let mut blocks = Vec::new();
        for d in diffs {
            if diffs.len() > 1 {
                rows.push(Row::File(file_name(d)));
            }
            let lines = diff_lines(d.old_text.as_deref(), &d.new_text);
            let base = rows.len();
            blocks.extend(hunks(&lines).into_iter().map(|h| base + h.start));
            let (mut old_n, mut new_n) = (0usize, 0usize);
            for l in lines {
                let num = match l.kind {
                    LineKind::Same => {
                        old_n += 1;
                        new_n += 1;
                        Some(new_n)
                    }
                    LineKind::Added => {
                        new_n += 1;
                        Some(new_n)
                    }
                    LineKind::Removed => {
                        old_n += 1;
                        Some(old_n)
                    }
                };
                rows.push(Row::Line { num, line: l });
            }
        }
        if rows.len() > MAX_ROWS {
            rows.truncate(MAX_ROWS);
            rows.push(Row::Cut);
            blocks.retain(|b| *b < MAX_ROWS);
        }
        BigDiff { chat_id, tool_id, accept, rows, blocks, current: 0, scroll: ScrollHandle::new(), focus: cx.focus_handle(), read_only: false }
    }

    /// The changes of a chat's copy (worktree): same view, without Aceptar / Rechazar.
    pub fn read_only(diffs: &[FileDiff], cx: &mut Context<Self>) -> Self {
        let mut v = BigDiff::new(String::new(), String::new(), diffs, None, cx);
        v.read_only = true;
        v
    }

    pub fn tool_id(&self) -> &str {
        &self.tool_id
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.focus.focus(window, cx);
    }

    fn go(&mut self, down: bool, cx: &mut Context<Self>) {
        let n = self.blocks.len();
        if n == 0 {
            return;
        }
        self.current = if down { (self.current + 1).min(n - 1) } else { self.current.saturating_sub(1) };
        // A few lines of context above the block.
        self.scroll.scroll_to_item(self.blocks[self.current].saturating_sub(3));
        cx.notify();
    }

    fn answer(&mut self, option_id: Option<String>, cx: &mut Context<Self>) {
        cx.emit(BigDiffEvent::Answer { chat_id: self.chat_id.clone(), tool_id: self.tool_id.clone(), option_id });
    }
}

impl Render for BigDiff {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let num_color = rgb(0x323a55);
        let rows = self.rows.iter().map(|r| match r {
            Row::File(name) => div().px_3().pt_2().pb_1().text_color(theme.muted_foreground).child(format!("// {name}")),
            Row::Cut => div().px_3().text_color(theme.muted_foreground).child("…"),
            Row::Line { num, line } => {
                let (sign, color) = match line.kind {
                    LineKind::Same => (" ", None),
                    LineKind::Removed => ("−", Some(theme.red)),
                    LineKind::Added => ("+", Some(theme.green)),
                };
                let text = if line.text.is_empty() { " ".to_string() } else { line.text.clone() };
                let row = h_flex()
                    .gap_2()
                    .child(div().w(px(44.)).flex_none().pr_2().flex().justify_end().text_color(num_color).children(num.map(|n| n.to_string())))
                    .child(div().w(px(12.)).flex_none().text_color(color.unwrap_or(theme.muted_foreground)).child(sign));
                let body = div().flex_1().whitespace_nowrap().child(text);
                match (line.kind, color) {
                    (LineKind::Removed, Some(c)) => row.bg(c.opacity(0.07)).child(body.text_color(theme.muted_foreground).line_through()),
                    (_, Some(c)) => row.bg(c.opacity(0.07)).child(body.text_color(theme.foreground)),
                    _ => row.child(body.text_color(theme.muted_foreground)),
                }
            }
        });
        let n = self.blocks.len();
        let where_ = if n == 0 { String::new() } else { tf(LANG, "bigdiff.block", &[("n", &(self.current + 1).to_string()), ("m", &n.to_string())]) };
        let header = h_flex()
            .px_3()
            .py_2()
            .gap_2()
            .flex_none()
            .border_b_1()
            .border_color(theme.border)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(theme.foreground).child(t(LANG, if self.read_only { "wt.changes_title" } else { "bigdiff.title" })))
            .child(div().text_xs().text_color(theme.muted_foreground).child(where_))
            .child(div().flex_1())
            .child(Button::new("bd-up").ghost().xsmall().label("↑").on_click(cx.listener(|this, _, _, cx| this.go(false, cx))))
            .child(Button::new("bd-down").ghost().xsmall().label("↓").on_click(cx.listener(|this, _, _, cx| this.go(true, cx))))
            .child(Button::new("bd-close").ghost().xsmall().label("✕").tooltip(t(LANG, "bigdiff.close")).on_click(cx.listener(|_, _, _, cx| cx.emit(BigDiffEvent::Close))));
        let wide = |id: &'static str, label: String| {
            div().id(id).flex_1().py(px(7.)).rounded(px(8.)).border_1().flex().justify_center().text_sm().font_weight(FontWeight::SEMIBOLD).cursor_pointer().child(label)
        };
        let accept = self.accept.clone();
        let footer = h_flex()
            .p_3()
            .gap_2()
            .flex_none()
            .border_t_1()
            .border_color(theme.border)
            .children(accept.map(|id| {
                wide("bd-accept", format!("✓ {}", t(LANG, "ai.accept")))
                    .bg(theme.green.opacity(0.12))
                    .border_color(theme.green.opacity(0.25))
                    .text_color(theme.green)
                    .hover(|s| s.bg(theme.green.opacity(0.2)))
                    .on_click(cx.listener(move |this, _, _, cx| this.answer(Some(id.clone()), cx)))
            }))
            .child(
                wide("bd-reject", t(LANG, "ai.reject"))
                    .bg(white().opacity(0.03))
                    .border_color(theme.border)
                    .text_color(theme.secondary_foreground)
                    .hover(|s| s.bg(white().opacity(0.06)))
                    .on_click(cx.listener(|this, _, _, cx| this.answer(None, cx))),
            );
        v_flex()
            .size_full()
            .bg(theme.background)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| match ev.keystroke.key.as_str() {
                "j" | "down" => this.go(true, cx),
                "k" | "up" => this.go(false, cx),
                "escape" => cx.emit(BigDiffEvent::Close),
                _ => {}
            }))
            .child(header)
            .child(
                div()
                    .id("bd-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_scroll()
                    .track_scroll(&self.scroll)
                    .py_1()
                    .font_family(theme.mono_font_family.clone())
                    .text_size(px(12.5))
                    .children(rows),
            )
            .when(!self.read_only, |v| v.child(footer))
    }
}
