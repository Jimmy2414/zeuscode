//! Drawing helpers for the Asistente panel: light markdown for the bubbles, the compact diff and the
//! permission card. The panel itself lives in `assistant.rs`.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Sizable, Theme};
use gpui_kit::*;
use zeus_agent::diff::{compact, diff_lines, DiffLine, LineKind};
use zeus_agent::types::{FileDiff, PermKind, PermOption, ToolInfo, ToolKind};
use zeus_core::{t, tf, Lang};

use super::assistant::{AssistantEvent, AssistantPanel};
use crate::model::chat::{PermCard, PermState};

const LANG: Lang = Lang::Es;
/// Unchanged lines kept around each change in a compact diff.
const DIFF_CONTEXT: usize = 2;
/// A diff longer than this is cut, with "…" at the end.
const MAX_DIFF_LINES: usize = 200;

/// A piece of an assistant bubble: prose (with inline styles) or a fenced code block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Text(String, Vec<(Range<usize>, Span)>),
    Code(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span {
    Bold,
    Code,
}

/// Splits on ``` fences; an unclosed fence (text still streaming in) runs to the end as code.
pub fn parse_markdown(src: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut prose: Vec<&str> = Vec::new();
    let mut code: Option<Vec<&str>> = None;
    for line in src.lines() {
        let fence = line.trim_start().starts_with("```");
        match (&mut code, fence) {
            (Some(c), true) => {
                out.push(Block::Code(c.join("\n")));
                code = None;
            }
            (Some(c), false) => c.push(line),
            (None, true) => {
                push_prose(&mut out, &prose);
                prose.clear();
                code = Some(Vec::new());
            }
            (None, false) => prose.push(line),
        }
    }
    match code {
        Some(c) => out.push(Block::Code(c.join("\n"))),
        None => push_prose(&mut out, &prose),
    }
    out
}

fn push_prose(out: &mut Vec<Block>, lines: &[&str]) {
    let text = lines.join("\n");
    let text = text.trim_matches('\n');
    if !text.trim().is_empty() {
        let (s, spans) = inline(text);
        out.push(Block::Text(s, spans));
    }
}

/// Strips `**bold**` and `` `code` `` markers and returns where each styled run sits in the result.
pub fn inline(src: &str) -> (String, Vec<(Range<usize>, Span)>) {
    let mut out = String::new();
    let mut spans = Vec::new();
    let mut rest = src;
    loop {
        let bold = rest.find("**");
        let tick = rest.find('`');
        let (at, marker, span) = match (bold, tick) {
            (Some(b), Some(c)) if c < b => (c, "`", Span::Code),
            (Some(b), _) => (b, "**", Span::Bold),
            (None, Some(c)) => (c, "`", Span::Code),
            (None, None) => {
                out.push_str(rest);
                break;
            }
        };
        let after = &rest[at + marker.len()..];
        match after.find(marker) {
            Some(end) if end > 0 => {
                out.push_str(&rest[..at]);
                let start = out.len();
                out.push_str(&after[..end]);
                spans.push((start..out.len(), span));
                rest = &after[end + marker.len()..];
            }
            _ => {
                // no closing marker: keep it as plain text
                out.push_str(&rest[..at + marker.len()]);
                rest = after;
            }
        }
    }
    (out, spans)
}

/// Compact diffs worked out once per tool and file (they only change when the agent sends new text).
/// A cached compact diff with the exact texts it was made from: any change of text (even one of the
/// same length) makes a new diff, so a card never shows an older change than the one asked.
type CachedDiff = (Option<String>, String, Vec<Option<DiffLine>>);

#[derive(Default)]
pub struct DiffCache(HashMap<(String, usize), CachedDiff>);

impl DiffCache {
    pub fn get(&mut self, tool_id: &str, idx: usize, d: &FileDiff) -> Vec<Option<DiffLine>> {
        let key = (tool_id.to_string(), idx);
        match self.0.get(&key) {
            Some((o, n, lines)) if *o == d.old_text && *n == d.new_text => lines.clone(),
            _ => {
                let lines = compact(&diff_lines(d.old_text.as_deref(), &d.new_text), DIFF_CONTEXT);
                self.0.insert(key, (d.old_text.clone(), d.new_text.clone(), lines.clone()));
                lines
            }
        }
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

fn file_name(p: &std::path::Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.to_string_lossy().to_string())
}

/// The compact diff of every file of a tool, removed lines red and struck, added lines green.
pub fn render_diffs(tool_id: &str, diffs: &[FileDiff], cache: &mut DiffCache, theme: &Theme) -> Div {
    let mut col = v_flex().text_size(px(12.5)).font_family(theme.mono_font_family.clone()).rounded(px(8.)).border_1().border_color(theme.border).bg(theme.background).py_1();
    for (i, d) in diffs.iter().enumerate() {
        if diffs.len() > 1 {
            col = col.child(div().px_2().text_color(theme.muted_foreground).child(format!("// {}", file_name(&d.path))));
        }
        let lines = cache.get(tool_id, i, d);
        for l in lines.iter().take(MAX_DIFF_LINES) {
            col = col.child(match l {
                None => div().px_2().text_color(theme.muted_foreground).child("…"),
                Some(l) => diff_row(l, theme),
            });
        }
        if lines.len() > MAX_DIFF_LINES {
            col = col.child(div().px_2().text_color(theme.muted_foreground).child("…"));
        }
    }
    col
}

fn diff_row(l: &DiffLine, theme: &Theme) -> Div {
    let (sign, color) = match l.kind {
        LineKind::Same => (" ", None),
        LineKind::Removed => ("−", Some(theme.red)),
        LineKind::Added => ("+", Some(theme.green)),
    };
    let text = if l.text.is_empty() { " ".to_string() } else { l.text.clone() };
    // As in the editor's diff on the page: the sign column colored, the line tinted, removed lines struck.
    let sign_col = div().w(px(12.)).flex_none().text_color(color.unwrap_or(theme.muted_foreground)).child(sign);
    let line = div().flex_1().whitespace_nowrap().overflow_hidden().child(text);
    let row = h_flex().px_2().gap_2().child(sign_col);
    match (l.kind, color) {
        (LineKind::Removed, Some(c)) => row.bg(c.opacity(0.07)).child(line.text_color(theme.muted_foreground).line_through()),
        (_, Some(c)) => row.bg(c.opacity(0.07)).child(line.text_color(theme.foreground)),
        _ => row.child(line.text_color(theme.muted_foreground)),
    }
}

fn is_edit(kind: ToolKind) -> bool {
    matches!(kind, ToolKind::Edit | ToolKind::Delete | ToolKind::Move)
}

/// The option Aceptar answers with: only "allow once". `None` means Aceptar is not shown.
pub fn accept_option(options: &[PermOption]) -> Option<String> {
    options.iter().find(|o| o.kind == PermKind::AllowOnce).map(|o| o.id.clone())
}

fn option_id(card: &PermCard, kind: PermKind) -> Option<String> {
    card.options.iter().find(|o| o.kind == kind).map(|o| o.id.clone())
}

/// The permission card: what the agent wants to do, the diff or command, and the buttons while it waits.
pub fn render_permission(
    idx: usize,
    card: &PermCard,
    tool: Option<&ToolInfo>,
    dirty_paths: &HashSet<PathBuf>,
    cache: &mut DiffCache,
    cx: &mut Context<AssistantPanel>,
) -> AnyElement {
    let theme = cx.theme().clone();
    let edit = tool.is_some_and(|t| is_edit(t.kind) && !t.diffs.is_empty());
    let title = match tool {
        Some(tl) if edit => tf(LANG, "ai.perm.edit", &[("file", &file_name(&tl.diffs[0].path))]),
        _ => t(LANG, "ai.perm.run"),
    };
    let body: AnyElement = match tool {
        Some(tl) if edit => render_diffs(&tl.id, &tl.diffs, cache, &theme).into_any_element(),
        Some(tl) => {
            let cmd = if tl.detail.is_empty() { tl.title.clone() } else { tl.detail.clone() };
            div().px_2().py_1().rounded_md().bg(theme.secondary).font_family(theme.mono_font_family.clone()).text_xs().child(cmd).into_any_element()
        }
        None => div().into_any_element(),
    };
    let dirty = tool.is_some_and(|tl| tl.diffs.iter().any(|d| dirty_paths.contains(&d.path)));
    let mut col = v_flex()
        .gap_2()
        .p_3()
        .rounded(px(10.))
        .border_1()
        .border_color(if card.state == PermState::Waiting { theme.yellow.opacity(0.4) } else { theme.border })
        .bg(theme.popover)
        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(theme.foreground).child(title))
        .child(body);
    if card.state != PermState::Waiting {
        let (key, color) = match card.state {
            PermState::Accepted => ("ai.accepted", theme.green),
            PermState::Rejected => ("ai.rejected", theme.red),
            _ => ("ai.cancelled", theme.muted_foreground),
        };
        return col.child(div().text_xs().text_color(color).line_through().child(t(LANG, key))).into_any_element();
    }
    if edit {
        let big_id = card.tool_id.clone();
        col = col.child(h_flex().child(Button::new(("ai-big", idx)).xsmall().link().label(t(LANG, "bigdiff.open")).on_click(cx.listener(move |_, _, _, cx| {
            cx.emit(AssistantEvent::OpenBigDiff { tool_id: big_id.clone() });
        }))));
    }
    let tool_id = card.tool_id.clone();
    let once = accept_option(&card.options);
    let always = option_id(card, PermKind::AllowAlways);
    let accept_label = t(LANG, if dirty { "ai.save_accept" } else { "ai.accept" });
    let (id_a, id_r, id_s) = (tool_id.clone(), tool_id.clone(), tool_id);
    // Aceptar answers "allow once" only; without that option it is hidden (never a silent always or reject)
    // The page's `.diffbar`: two buttons filling the row. Rechazar stays the default (Esc).
    let wide = |id: ElementId, label: String| {
        div().id(id).flex_1().py(px(7.)).rounded(px(8.)).border_1().flex().justify_center().text_sm().font_weight(FontWeight::SEMIBOLD).cursor_pointer().child(label)
    };
    let mut buttons = h_flex().w_full().gap_2().children(once.map(|once| {
        wide(("ai-accept", idx).into(), format!("✓ {accept_label}"))
            .bg(theme.green.opacity(0.12))
            .border_color(theme.green.opacity(0.25))
            .text_color(theme.green)
            .hover(|s| s.bg(theme.green.opacity(0.2)))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(AssistantEvent::Answer { tool_id: id_a.clone(), option_id: Some(once.clone()), save_first: dirty });
            }))
    }));
    buttons = buttons.child(
        wide(("ai-reject", idx).into(), t(LANG, "ai.reject"))
            .bg(white().opacity(0.03))
            .border_color(theme.border)
            .text_color(theme.secondary_foreground)
            .hover(|s| s.bg(white().opacity(0.06)))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(AssistantEvent::Answer { tool_id: id_r.clone(), option_id: None, save_first: false });
            })),
    );
    col = col.child(buttons);
    if let Some(always) = always {
        col = col.child(h_flex().child(Button::new(("ai-always", idx)).xsmall().link().label(t(LANG, "ai.allow_always")).on_click(cx.listener(move |_, _, _, cx| {
            cx.emit(AssistantEvent::Answer { tool_id: id_s.clone(), option_id: Some(always.clone()), save_first: dirty });
        }))));
    }
    col.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{accept_option, inline, parse_markdown, Block, DiffCache, Span};
    use zeus_agent::types::{FileDiff, PermKind, PermOption};

    fn opt(id: &str, kind: PermKind) -> PermOption {
        PermOption { id: id.into(), name: id.into(), kind }
    }

    #[test]
    fn accept_is_only_allow_once() {
        assert_eq!(accept_option(&[opt("always", PermKind::AllowAlways), opt("no", PermKind::RejectOnce)]), None);
        assert_eq!(accept_option(&[opt("always", PermKind::AllowAlways), opt("once", PermKind::AllowOnce)]), Some("once".into()));
        assert_eq!(accept_option(&[opt("no", PermKind::RejectOnce)]), None);
        assert_eq!(accept_option(&[]), None);
    }

    /// Final review I5: new text of the same length must not reuse the old rendering.
    #[test]
    fn diff_cache_sees_same_length_change() {
        let mut cache = DiffCache::default();
        let d = |old: &str, new: &str| FileDiff { path: "a.txt".into(), old_text: Some(old.into()), new_text: new.into() };
        let first = cache.get("t", 0, &d("uno\n", "dos\n"));
        let second = cache.get("t", 0, &d("uno\n", "tres"));
        assert_ne!(first, second);
        assert_eq!(second, cache.get("t", 0, &d("uno\n", "tres")), "same text: same lines");
        let new_file = cache.get("t", 0, &FileDiff { path: "a.txt".into(), old_text: None, new_text: "tres".into() });
        assert_ne!(second, new_file, "old_text None vs Some is a change too");
    }

    #[test]
    fn inline_bold_and_code() {
        let (s, spans) = inline("usa **qty** en `total()` ya");
        assert_eq!(s, "usa qty en total() ya");
        assert_eq!(spans, vec![(4..7, Span::Bold), (11..18, Span::Code)]);
    }

    #[test]
    fn inline_unclosed_marker_is_plain() {
        let (s, spans) = inline("a ** b `c");
        assert_eq!(s, "a ** b `c");
        assert!(spans.is_empty());
    }

    #[test]
    fn fences_split_blocks_and_unclosed_runs_to_end() {
        let b = parse_markdown("hola\n```rust\nlet x = 1;\n```\nchau\n```\nsigue");
        assert_eq!(b.len(), 4);
        assert_eq!(b[1], Block::Code("let x = 1;".into()));
        assert_eq!(b[3], Block::Code("sigue".into()));
    }
}
