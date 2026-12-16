//! "Cambios en <archivo>": a file's diff in the center, in place of the editor.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use zeus_core::{t, tf, Lang};
use zeus_git::{DiffKind, DiffLine};

const LANG: Lang = Lang::Es;
/// Longer diffs are not drawn (they'd freeze the window); the terminal can show them.
pub const MAX_DIFF_LINES: usize = 5000;

pub struct CloseDiff;

impl EventEmitter<CloseDiff> for DiffView {}

pub struct DiffView {
    path: String,
    lines: Vec<DiffLine>,
}

/// What the view shows for a diff: the lines, or why not.
#[derive(Debug, PartialEq, Eq)]
pub enum DiffContent {
    Lines,
    Binary,
    TooBig,
    Empty,
}

pub fn classify(lines: &[DiffLine]) -> DiffContent {
    if lines.iter().any(|l| l.kind == DiffKind::Meta && l.text.starts_with("Binary files")) {
        DiffContent::Binary
    } else if lines.len() > MAX_DIFF_LINES {
        DiffContent::TooBig
    } else if !lines.iter().any(|l| matches!(l.kind, DiffKind::Added | DiffKind::Removed)) {
        DiffContent::Empty
    } else {
        DiffContent::Lines
    }
}

impl DiffView {
    pub fn new(path: String, lines: Vec<DiffLine>) -> Self {
        DiffView { path, lines }
    }
}

impl Render for DiffView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let th = cx.theme();
        let header = h_flex()
            .px_2()
            .py_1()
            .gap_2()
            .border_b_1()
            .border_color(th.border)
            .child(div().flex_1().child(tf(LANG, "git.diff_title", &[("file", &self.path)])))
            .child(
                Button::new("diff-back")
                    .ghost()
                    .small()
                    .label(t(LANG, "git.back_to_editor"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(CloseDiff))),
            );
        let notice = match classify(&self.lines) {
            DiffContent::Binary => Some(t(LANG, "git.binary")),
            DiffContent::TooBig => Some(t(LANG, "git.too_big")),
            DiffContent::Empty => Some(t(LANG, "git.no_diff")),
            DiffContent::Lines => None,
        };
        let body: AnyElement = match notice {
            Some(n) => div().p_4().text_color(th.muted_foreground).child(n).into_any_element(),
            None => {
                let added_bg = th.green.opacity(0.15);
                let removed_bg = th.red.opacity(0.15);
                let muted = th.muted_foreground;
                let num = |n: Option<u32>| n.map(|n| n.to_string()).unwrap_or_default();
                div()
                    .id("diff-lines")
                    .flex_1()
                    .overflow_y_scroll()
                    .font_family(th.mono_font_family.clone())
                    .text_size(th.mono_font_size)
                    .children(self.lines.iter().filter(|l| l.kind != DiffKind::Meta).map(|l| {
                        let (bg, sign, color) = match l.kind {
                            DiffKind::Added => (Some(added_bg), "+", None),
                            DiffKind::Removed => (Some(removed_bg), "−", None),
                            DiffKind::Hunk => (None, "", Some(muted)),
                            _ => (None, " ", None),
                        };
                        h_flex()
                            .w_full()
                            .when_some(bg, |d, bg| d.bg(bg))
                            .child(div().w(px(44.)).text_right().pr_1().text_color(muted).child(num(l.old_no)))
                            .child(div().w(px(44.)).text_right().pr_2().text_color(muted).child(num(l.new_no)))
                            .child(div().w(px(14.)).child(sign))
                            .child(
                                div()
                                    .whitespace_nowrap()
                                    .when_some(color, |d, c| d.text_color(c))
                                    .child(if l.text.is_empty() { " ".to_string() } else { l.text.clone() }),
                            )
                    }))
                    .into_any_element()
            }
        };
        v_flex().size_full().child(header).child(body)
    }
}
