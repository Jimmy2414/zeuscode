//! The conflict resolver, in the center: each clash of a file as two blocks ("lo tuyo" / "lo que
//! viene") with buttons to keep one, both or a hand-written text. Every choice is written to the
//! file at once; "Marcar resuelto" stages it and moves on to the next file with conflicts.

use std::path::PathBuf;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable as _, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use zeus_core::{t, tf, Lang, SystemRunner};
use zeus_git::{Choice, Conflict, GitError, MergeKind, Segment, Side};

const LANG: Lang = Lang::Es;
/// Lines of unchanged text shown around each block; the rest folds into "… n líneas iguales …".
const CONTEXT: usize = 3;
/// Most characters of a side sent to the AI.
const AI_MAX: usize = 3000;

pub enum ConflictEvent {
    Close,
    /// The file is resolved; `next` is another file still with conflicts.
    Resolved { path: String, next: Option<String> },
    AskAi(String),
    OpenInEditor(PathBuf),
    Notify(String),
}

impl EventEmitter<ConflictEvent> for ConflictView {}

/// What kind of clash the file has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    /// Text with markers (or none left: the user can mark it resolved).
    Text(Vec<Segment>),
    /// One side deleted the file: (ours exists, theirs exists).
    Deleted(bool, bool),
    Binary,
}

/// Reads the conflicted file (blocking: call it off the UI thread).
pub fn load(root: &std::path::Path, path: &str) -> Result<Body, GitError> {
    let r = SystemRunner::default();
    let (ours, theirs) = zeus_git::conflict_sides(&r, root, path)?;
    if !(ours && theirs) {
        return Ok(Body::Deleted(ours, theirs));
    }
    let bytes = std::fs::read(root.join(path)).map_err(|e| GitError::Failed(e.to_string()))?;
    if bytes.contains(&0) {
        return Ok(Body::Binary);
    }
    Ok(Body::Text(zeus_git::parse_conflicts(&String::from_utf8_lossy(&bytes))))
}

pub struct ConflictView {
    root: PathBuf,
    path: String,
    kind: MergeKind,
    body: Body,
    choices: Vec<Option<Choice>>,
    /// The block being written by hand, and its text box.
    editing: Option<(usize, Entity<TextareaState>)>,
    working: bool,
}

/// The `Choice` that means "mine": in a rebase git's "theirs" is the user's own commit.
pub fn mine(kind: MergeKind) -> Choice {
    match kind {
        MergeKind::Merge => Choice::Ours,
        MergeKind::Rebase => Choice::Theirs,
    }
}

fn incoming(kind: MergeKind) -> Choice {
    match kind {
        MergeKind::Merge => Choice::Theirs,
        MergeKind::Rebase => Choice::Ours,
    }
}

/// (mine text, mine label, incoming text, incoming label) of a block.
pub fn sides(c: &Conflict, kind: MergeKind) -> (&str, &str, &str, &str) {
    match kind {
        MergeKind::Merge => (&c.ours, &c.ours_label, &c.theirs, &c.theirs_label),
        MergeKind::Rebase => (&c.theirs, &c.theirs_label, &c.ours, &c.ours_label),
    }
}

/// The prompt for "✦ Ayuda IA" on block `k` (0-based) of `total`.
pub fn ai_prompt(path: &str, c: &Conflict, kind: MergeKind, k: usize, total: usize) -> String {
    let (m, ml, i, il) = sides(c, kind);
    let cut = |s: &str| s.chars().take(AI_MAX).collect::<String>();
    tf(LANG, "conflict.ai_prompt", &[("file", path), ("k", &(k + 1).to_string()), ("total", &total.to_string()), ("mine", &cut(m)), ("mine_label", ml), ("theirs", &cut(i)), ("theirs_label", il)])
}

/// The lines of common text shown around blocks: `(shown before the fold, folded count, shown after)`.
pub fn fold(text: &str, first: bool, last: bool) -> (String, usize, String) {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let head = if first { 0 } else { CONTEXT };
    let tail = if last { 0 } else { CONTEXT };
    if lines.len() <= head + tail + 1 {
        return (lines.concat(), 0, String::new());
    }
    // A block right after shows its lines before it (tail); one right before shows the ones after it (head).
    let before = lines[..head].concat();
    let after = lines[lines.len() - tail..].concat();
    (before, lines.len() - head - tail, after)
}

impl ConflictView {
    pub fn new(root: PathBuf, path: String, kind: MergeKind, body: Body) -> Self {
        let n = match &body {
            Body::Text(segs) => segs.iter().filter(|s| matches!(s, Segment::Conflict(_))).count(),
            _ => 0,
        };
        ConflictView { root, path, kind, body, choices: vec![None; n], editing: None, working: false }
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    fn total(&self) -> usize {
        self.choices.len()
    }

    fn left(&self) -> usize {
        self.choices.iter().filter(|c| c.is_none()).count()
    }

    /// Writes the file with the choices made so far (blocks without one keep their markers).
    fn write(&mut self, cx: &mut Context<Self>) {
        let Body::Text(segs) = &self.body else { return };
        let text = zeus_git::render_conflicts(segs, &self.choices);
        if let Err(e) = std::fs::write(self.root.join(&self.path), text) {
            cx.emit(ConflictEvent::Notify(e.to_string()));
        }
    }

    fn choose(&mut self, k: usize, choice: Option<Choice>, cx: &mut Context<Self>) {
        if let Some(c) = self.choices.get_mut(k) {
            *c = choice;
        }
        self.editing = None;
        self.write(cx);
        cx.notify();
    }

    fn start_edit(&mut self, k: usize, c: &Conflict, window: &mut Window, cx: &mut Context<Self>) {
        let (m, _, i, _) = sides(c, self.kind);
        let both = if m.is_empty() || m.ends_with('\n') { format!("{m}{i}") } else { format!("{m}\n{i}") };
        let text = both.trim_end_matches(['\n', '\r']).to_string();
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 16));
        input.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            s.focus(window, cx);
        });
        self.editing = Some((k, input));
        cx.notify();
    }

    /// Stages the file (or keeps/deletes it with `side`) off the UI thread, then says which file is next.
    fn finish(&mut self, side: Option<Side>, window: &mut Window, cx: &mut Context<Self>) {
        let (root, path) = (self.root.clone(), self.path.clone());
        self.working = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let p = path.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let r = SystemRunner::default();
                    match side {
                        Some(s) => zeus_git::take_side(&r, &root, &p, s)?,
                        None => zeus_git::mark_resolved(&r, &root, &p)?,
                    }
                    Ok::<_, GitError>(zeus_git::unmerged(&r, &root)?.into_iter().find(|f| f != &p))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.working = false;
                match result {
                    Ok(next) => cx.emit(ConflictEvent::Resolved { path, next }),
                    Err(e) => cx.emit(ConflictEvent::Notify(e.message(LANG))),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The side for "todo el archivo: lo mío / lo que viene" in git's terms.
    fn git_side(&self, mine_side: bool) -> Side {
        match (self.kind, mine_side) {
            (MergeKind::Merge, true) | (MergeKind::Rebase, false) => Side::Ours,
            _ => Side::Theirs,
        }
    }

    fn render_code(text: &str, theme: &gpui_kit::component::Theme) -> Div {
        v_flex().font_family(theme.mono_font_family.clone()).text_size(theme.mono_font_size).children(
            text.split_inclusive('\n').map(|l| {
                let l = l.trim_end_matches(['\n', '\r']);
                div().px_3().whitespace_nowrap().child(if l.is_empty() { " ".to_string() } else { l.replace('\t', "    ") })
            }),
        )
    }

    fn render_block(&self, k: usize, c: &Conflict, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let (m, ml, i, il) = sides(c, self.kind);
        let total = self.total();
        if let Some((ek, input)) = &self.editing {
            if *ek == k {
                let input = input.clone();
                return v_flex()
                    .my_1()
                    .p_2()
                    .gap_1()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(theme.yellow)
                    .child(Textarea::new(&input).small())
                    .child(
                        h_flex()
                            .gap_1()
                            .child(Button::new(("cf-edit-ok", k)).primary().xsmall().label(t(LANG, "conflict.edit_done")).on_click(cx.listener(move |this, _, _, cx| {
                                let text = input.read(cx).value().to_string();
                                this.choose(k, Some(Choice::Custom(text)), cx);
                            })))
                            .child(Button::new(("cf-edit-cancel", k)).ghost().xsmall().label(t(LANG, "conflict.back")).on_click(cx.listener(|this, _, _, cx| {
                                this.editing = None;
                                cx.notify();
                            }))),
                    )
                    .into_any_element();
            }
        }
        if let Some(choice) = self.choices.get(k).cloned().flatten() {
            let text = zeus_git::render_conflicts(&[Segment::Conflict(c.clone())], &[Some(choice)]);
            return v_flex()
                .my_1()
                .rounded(px(6.))
                .bg(theme.green.opacity(0.08))
                .child(
                    h_flex()
                        .px_3()
                        .py_1()
                        .gap_2()
                        .text_size(px(11.))
                        .text_color(theme.green)
                        .child(div().flex_1().child(t(LANG, "conflict.chosen")))
                        .child(Button::new(("cf-undo", k)).ghost().xsmall().label(t(LANG, "conflict.undo")).on_click(cx.listener(move |this, _, _, cx| this.choose(k, None, cx)))),
                )
                .child(Self::render_code(&text, &theme).pb_1())
                .into_any_element();
        }
        let side = |label_key: &str, who: &str, text: &str, color: Hsla| {
            v_flex()
                .bg(color.opacity(0.07))
                .child(
                    h_flex()
                        .px_3()
                        .py(px(3.))
                        .gap_2()
                        .text_size(px(11.))
                        .bg(color.opacity(0.12))
                        .text_color(color)
                        .child(format!("● {}", t(LANG, label_key)))
                        .child(div().text_color(theme.muted_foreground).child(who.to_string())),
                )
                .child(if text.is_empty() {
                    div().px_3().py_1().text_size(px(11.)).text_color(theme.muted_foreground).child(t(LANG, "conflict.empty_side")).into_any_element()
                } else {
                    Self::render_code(text, &theme).py_1().into_any_element()
                })
        };
        let (mine_c, inc_c) = (mine(self.kind), incoming(self.kind));
        let prompt = ai_prompt(&self.path, c, self.kind, k, total);
        let block = c.clone();
        v_flex()
            .my_1()
            .rounded(px(6.))
            .overflow_hidden()
            .border_1()
            .border_color(theme.border)
            .child(side("conflict.mine", ml, m, theme.blue))
            .child(side("conflict.theirs", il, i, theme.cyan))
            .child(
                h_flex()
                    .px_2()
                    .py_1()
                    .gap_1()
                    .flex_wrap()
                    .bg(theme.secondary)
                    .child(Button::new(("cf-mine", k)).small().label(t(LANG, "conflict.use_mine")).on_click(cx.listener(move |this, _, _, cx| this.choose(k, Some(mine_c.clone()), cx))))
                    .child(Button::new(("cf-theirs", k)).small().label(t(LANG, "conflict.use_theirs")).on_click(cx.listener(move |this, _, _, cx| this.choose(k, Some(inc_c.clone()), cx))))
                    .child(Button::new(("cf-both", k)).small().label(t(LANG, "conflict.both")).on_click(cx.listener(move |this, _, _, cx| {
                        // "Ambos" is always mine first, in the user's terms.
                        let c = if this.kind == MergeKind::Merge { Choice::Both } else { Choice::BothTheirsFirst };
                        this.choose(k, Some(c), cx)
                    })))
                    .child(Button::new(("cf-both-rev", k)).ghost().small().label(t(LANG, "conflict.both_rev")).on_click(cx.listener(move |this, _, _, cx| {
                        let c = if this.kind == MergeKind::Merge { Choice::BothTheirsFirst } else { Choice::Both };
                        this.choose(k, Some(c), cx)
                    })))
                    .child(Button::new(("cf-edit", k)).ghost().small().label(t(LANG, "conflict.edit")).on_click(cx.listener(move |this, _, window, cx| this.start_edit(k, &block, window, cx))))
                    .child(Button::new(("cf-ai", k)).ghost().small().text_color(theme.magenta).label(t(LANG, "conflict.ai")).on_click(cx.listener(move |_, _, _, cx| cx.emit(ConflictEvent::AskAi(prompt.clone()))))),
            )
            .into_any_element()
    }
}

impl Render for ConflictView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let full = self.root.join(&self.path);
        let header = h_flex()
            .px_3()
            .py_2()
            .gap_2()
            .flex_none()
            .border_b_1()
            .border_color(theme.border)
            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().font_weight(FontWeight::BOLD).child(tf(LANG, "conflict.title", &[("file", &self.path)])))
            .when(matches!(self.body, Body::Text(_)) && self.total() > 0, |h| {
                h.child(div().text_xs().text_color(if self.left() > 0 { theme.danger } else { theme.green }).child(tf(LANG, "conflict.count", &[("left", &self.left().to_string()), ("total", &self.total().to_string())])))
            })
            .when(matches!(self.body, Body::Text(_)), |h| {
                h.child(Button::new("cf-all-mine").ghost().xsmall().label(t(LANG, "conflict.all_mine")).disabled(self.working).on_click(cx.listener(|this, _, window, cx| {
                    let s = this.git_side(true);
                    this.finish(Some(s), window, cx)
                })))
                .child(Button::new("cf-all-theirs").ghost().xsmall().label(t(LANG, "conflict.all_theirs")).disabled(self.working).on_click(cx.listener(|this, _, window, cx| {
                    let s = this.git_side(false);
                    this.finish(Some(s), window, cx)
                })))
                .child(Button::new("cf-editor").ghost().xsmall().label(t(LANG, "conflict.open_editor")).on_click(cx.listener(move |_, _, _, cx| cx.emit(ConflictEvent::OpenInEditor(full.clone())))))
            })
            .child(Button::new("cf-close").ghost().xsmall().label("×").on_click(cx.listener(|_, _, _, cx| cx.emit(ConflictEvent::Close))));

        let body: AnyElement = match self.body.clone() {
            Body::Binary | Body::Deleted(..) => {
                let (note, keep_mine, drop_label) = match &self.body {
                    Body::Deleted(false, _) => (t(LANG, "conflict.deleted_mine"), false, true),
                    Body::Deleted(_, false) => (t(LANG, "conflict.deleted_theirs"), true, true),
                    _ => (t(LANG, "conflict.binary"), true, false),
                };
                let (a, b) = if drop_label {
                    // Mantener = the side that still has the file; Borrar = the one that deleted it.
                    let keep = if keep_mine { self.git_side(true) } else { self.git_side(false) };
                    let drop = if keep_mine { self.git_side(false) } else { self.git_side(true) };
                    ((t(LANG, "conflict.keep"), keep), (t(LANG, "conflict.delete"), drop))
                } else {
                    ((t(LANG, "conflict.use_mine"), self.git_side(true)), (t(LANG, "conflict.use_theirs"), self.git_side(false)))
                };
                v_flex()
                    .p_4()
                    .gap_3()
                    .child(div().text_color(theme.secondary_foreground).child(note))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Button::new("cf-side-a").primary().small().label(a.0).disabled(self.working).on_click(cx.listener(move |this, _, window, cx| this.finish(Some(a.1), window, cx))))
                            .child(Button::new("cf-side-b").small().label(b.0).disabled(self.working).on_click(cx.listener(move |this, _, window, cx| this.finish(Some(b.1), window, cx)))),
                    )
                    .into_any_element()
            }
            Body::Text(segs) => {
                let n = segs.len();
                let mut k = 0;
                let mut items: Vec<AnyElement> = Vec::new();
                if self.total() == 0 {
                    items.push(div().p_3().text_color(theme.secondary_foreground).child(t(LANG, "conflict.no_markers")).into_any_element());
                }
                for (ix, s) in segs.iter().enumerate() {
                    match s {
                        Segment::Common(text) => {
                            if self.total() == 0 {
                                continue;
                            }
                            let (before, folded, after) = fold(text, ix == 0, ix + 1 == n);
                            items.push(Self::render_code(&before, &theme).text_color(theme.secondary_foreground).into_any_element());
                            if folded > 0 {
                                items.push(div().px_3().py(px(2.)).text_size(px(11.)).text_color(theme.muted_foreground).child(tf(LANG, "conflict.same_lines", &[("n", &folded.to_string())])).into_any_element());
                            }
                            items.push(Self::render_code(&after, &theme).text_color(theme.secondary_foreground).into_any_element());
                        }
                        Segment::Conflict(c) => {
                            items.push(self.render_block(k, c, cx));
                            k += 1;
                        }
                    }
                }
                let done = self.left() == 0;
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .child(v_flex().id("cf-scroll").flex_1().min_h_0().overflow_y_scroll().p_2().children(items))
                    .child(
                        h_flex()
                            .flex_none()
                            .px_3()
                            .py_2()
                            .gap_2()
                            .border_t_1()
                            .border_color(theme.border)
                            .child(div().flex_1().text_xs().text_color(theme.muted_foreground).child(tf(LANG, "conflict.count", &[("left", &self.left().to_string()), ("total", &self.total().to_string())])))
                            .child(Button::new("cf-done").primary().small().label(t(LANG, "conflict.mark_resolved")).disabled(!done || self.working).on_click(cx.listener(|this, _, window, cx| this.finish(None, window, cx)))),
                    )
                    .into_any_element()
            }
        };
        v_flex().size_full().child(header).child(body)
    }
}
