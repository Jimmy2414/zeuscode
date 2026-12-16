//! The "Buscar" tab (Ctrl+Shift+F): searches the whole project in the background as you type,
//! grouped by file; a click opens the file at that line. Ctrl+F inside a file is the editor's own panel.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Selectable as _, Sizable};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use zeus_core::{t, tf, Lang};

use crate::model::search::{query_error, search, Hit, SearchOpts};

const LANG: Lang = Lang::Es;
const DEBOUNCE: Duration = Duration::from_millis(250);

pub enum ProjectSearchEvent {
    Open { path: PathBuf, line: u32 },
}

impl EventEmitter<ProjectSearchEvent> for ProjectSearch {}

/// One row of the list: a file header or one hit (same height, for `uniform_list`).
enum Row {
    File { rel: String, count: usize },
    Hit(Hit),
}

pub struct ProjectSearch {
    root: Option<PathBuf>,
    input: Entity<InputState>,
    opts: SearchOpts,
    rows: Vec<Row>,
    hits: usize,
    files: usize,
    truncated: bool,
    searching: bool,
    /// A regex that cannot be used, shown instead of "Sin resultados".
    error: Option<String>,
    generation: u64,
    cancel: Arc<AtomicBool>,
    _subs: Vec<Subscription>,
}

fn group(root: &Path, hits: Vec<Hit>) -> (Vec<Row>, usize) {
    let mut rows = Vec::new();
    let mut files = 0;
    let mut i = 0;
    while i < hits.len() {
        let path = hits[i].path.clone();
        let n = hits[i..].iter().take_while(|h| h.path == path).count();
        let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
        rows.push(Row::File { rel, count: n });
        files += 1;
        rows.extend(hits[i..i + n].iter().cloned().map(Row::Hit));
        i += n;
    }
    (rows, files)
}

impl ProjectSearch {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t(LANG, "search.placeholder")));
        let subs = vec![cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::Change) {
                this.schedule(window, cx);
            }
        })];
        ProjectSearch {
            root: None,
            input,
            opts: SearchOpts::default(),
            rows: Vec::new(),
            hits: 0,
            files: 0,
            truncated: false,
            searching: false,
            error: None,
            generation: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            _subs: subs,
        }
    }

    pub fn set_root(&mut self, root: Option<PathBuf>, cx: &mut Context<Self>) {
        self.root = root;
        self.cancel.store(true, Ordering::Relaxed);
        self.rows.clear();
        self.hits = 0;
        self.files = 0;
        self.truncated = false;
        cx.notify();
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |s, cx| s.focus(window, cx));
    }

    /// Waits `DEBOUNCE` after the last keystroke, cancels the running search and starts a new one.
    fn schedule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.generation += 1;
        let gen = self.generation;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            let _ = this.update(cx, |this, cx| {
                if this.generation == gen {
                    this.run(cx);
                }
            });
        })
        .detach();
    }

    fn run(&mut self, cx: &mut Context<Self>) {
        self.cancel.store(true, Ordering::Relaxed);
        let Some(root) = self.root.clone() else { return };
        let query = self.input.read(cx).value().to_string();
        self.error = if query.is_empty() { None } else { query_error(&query, self.opts) };
        if query.is_empty() || self.error.is_some() {
            self.rows.clear();
            self.hits = 0;
            self.files = 0;
            self.truncated = false;
            self.searching = false;
            cx.notify();
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = cancel.clone();
        let opts = self.opts;
        let gen = self.generation;
        self.searching = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = root.clone();
            let (hits, truncated) = cx.background_executor().spawn(async move { search(&r, &query, opts, &cancel) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != gen {
                    return;
                }
                this.hits = hits.len();
                let (rows, files) = group(&root, hits);
                this.rows = rows;
                this.files = files;
                this.truncated = truncated;
                this.searching = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle(&mut self, which: u8, cx: &mut Context<Self>) {
        match which {
            0 => self.opts.case = !self.opts.case,
            1 => self.opts.word = !self.opts.word,
            _ => self.opts.regex = !self.opts.regex,
        }
        self.generation += 1;
        self.run(cx);
    }

    fn render_row(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        match &self.rows[ix] {
            Row::File { rel, count } => h_flex()
                .id(("search-file", ix))
                .h(px(22.))
                .px_2()
                .gap_2()
                .text_xs()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(rel.clone()))
                .child(div().text_color(theme.muted_foreground).child(count.to_string()))
                .into_any_element(),
            Row::Hit(hit) => {
                let highlights: Vec<(std::ops::Range<usize>, HighlightStyle)> = hit
                    .ranges
                    .iter()
                    .map(|r| (r.clone(), HighlightStyle { background_color: Some(theme.warning.opacity(0.35)), font_weight: Some(FontWeight::BOLD), ..Default::default() }))
                    .collect();
                let (path, line) = (hit.path.clone(), hit.line);
                h_flex()
                    .id(("search-hit", ix))
                    .h(px(22.))
                    .pl_6()
                    .pr_2()
                    .gap_2()
                    .text_xs()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.list_hover))
                    .child(div().w(px(36.)).flex_none().text_color(theme.muted_foreground).child(format!("{line}")))
                    .child(div().overflow_hidden().whitespace_nowrap().child(StyledText::new(hit.text.clone()).with_highlights(highlights)))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(ProjectSearchEvent::Open { path: path.clone(), line })))
                    .into_any_element()
            }
        }
    }
}

impl Render for ProjectSearch {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let opt = |id: &'static str, label: &'static str, on: bool, which: u8, cx: &mut Context<Self>| {
            Button::new(id).xsmall().ghost().label(label).selected(on).tooltip(t(LANG, match which {
                0 => "search.case",
                1 => "search.word",
                _ => "search.regex",
            })).on_click(cx.listener(move |this, _, _, cx| this.toggle(which, cx)))
        };
        let status = if let Some(e) = &self.error {
            tf(LANG, "search.bad_regex", &[("error", e)])
        } else if self.searching {
            t(LANG, "search.searching")
        } else if self.input.read(cx).value().is_empty() {
            String::new()
        } else if self.hits == 0 {
            t(LANG, "search.none")
        } else {
            tf(LANG, "search.count", &[("n", &self.hits.to_string()), ("files", &self.files.to_string())])
        };
        let view = cx.entity();
        v_flex()
            .size_full()
            .child(
                v_flex()
                    .p_2()
                    .gap_1()
                    .child(Input::new(&self.input).small())
                    .child(
                        h_flex()
                            .gap_1()
                            .child(opt("search-case", "Aa", self.opts.case, 0, cx))
                            .child(opt("search-word", "ab", self.opts.word, 1, cx))
                            .child(opt("search-regex", ".*", self.opts.regex, 2, cx)),
                    )
                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child(status))
                    .children(self.truncated.then(|| div().text_xs().text_color(cx.theme().warning).child(t(LANG, "search.truncated")))),
            )
            .child(
                uniform_list("search-rows", self.rows.len(), move |range, _window, cx| {
                    view.update(cx, |this, cx| range.map(|ix| this.render_row(ix, cx)).collect::<Vec<_>>())
                })
                .flex_1(),
            )
    }
}
