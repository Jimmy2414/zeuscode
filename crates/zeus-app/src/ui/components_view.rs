//! Ver → Componentes (and the installer's checkboxes): what ZeusCode needs, whether it is there, and
//! a Descargar button that fetches the pinned official copy (checked by SHA-256) into its own folder.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable as _, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use zeus_core::{t, tf, Lang, SystemRunner};

use crate::components_install::download_and_unpack;
use crate::model::components::{detect, path_dirs, tools_dir, with_tools_path, Component};

const LANG: Lang = Lang::Es;

#[derive(Clone, Debug)]
enum State {
    Checking,
    Found(PathBuf),
    Missing,
    Downloading,
    Failed(String),
}

pub enum ComponentsEvent {
    Close,
    /// A component was just installed (the workspace refreshes what depends on it).
    Installed(Component),
    /// Claude Code keeps its official installer: the workspace types it in the terminal.
    InstallClaude,
    /// 📐 Ask Claude to set up the missing best practices (their locale keys).
    FixPractices(Vec<&'static str>),
}

impl EventEmitter<ComponentsEvent> for ComponentsView {}

pub struct ComponentsView {
    rows: Vec<(Component, State)>,
    /// Bytes downloaded so far by the running download.
    bytes: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
    /// What is left to download, in order (from the installer or several clicks).
    queue: Vec<Component>,
    busy: bool,
    /// 📐 The open project's name and its best-practices checklist.
    practices: Option<(String, Vec<crate::model::practices::Practice>)>,
}

fn label(c: Component) -> String {
    t(LANG, &format!("comp.{}", c.id()))
}

/// The tools folders go after the user's PATH (re-read from the registry first).
fn reapply_path() {
    zeus_core::job::refresh_path();
    let current = std::env::var("PATH").unwrap_or_default();
    std::env::set_var("PATH", with_tools_path(&current, &path_dirs(&tools_dir())));
}

fn board_data_dir() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("ZeusCode").join("board-data")
}

impl ComponentsView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut v = ComponentsView {
            rows: Component::ALL.iter().map(|c| (*c, State::Checking)).collect(),
            bytes: Arc::new(AtomicU64::new(0)),
            cancel: Arc::new(AtomicBool::new(false)),
            queue: Vec::new(),
            busy: false,
            practices: None,
        };
        v.recheck(cx);
        v
    }

    fn state(&self, c: Component) -> &State {
        &self.rows.iter().find(|(x, _)| *x == c).expect("every component has a row").1
    }

    fn set(&mut self, c: Component, s: State) {
        if let Some(r) = self.rows.iter_mut().find(|(x, _)| *x == c) {
            r.1 = s;
        }
    }

    /// Looks for every component again (off the UI thread).
    fn recheck(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    let path = std::env::var("PATH").unwrap_or_default();
                    let tools = tools_dir();
                    Component::ALL.map(|c| (c, detect(c, &path, &tools)))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                for (c, f) in found {
                    if !matches!(this.state(c), State::Downloading) {
                        this.set(c, f.map_or(State::Missing, State::Found));
                    }
                }
                this.next(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// 📐 Checks the open project's best practices (off the UI thread).
    pub fn set_project(&mut self, root: Option<PathBuf>, cx: &mut Context<Self>) {
        let Some(root) = root else {
            self.practices = None;
            return;
        };
        cx.spawn(async move |this, cx| {
            let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let list = cx.background_executor().spawn(async move { crate::model::practices::checklist(&root) }).await;
            let _ = this.update(cx, |this, cx| {
                this.practices = Some((name, list));
                cx.notify();
            });
        })
        .detach();
    }

    /// Downloads these (the installer's checkboxes); the ones already there are skipped.
    pub fn want(&mut self, list: Vec<Component>, cx: &mut Context<Self>) {
        for c in list {
            if !self.queue.contains(&c) {
                self.queue.push(c);
            }
        }
        self.next(cx);
    }

    /// Starts the next queued component that is missing (one at a time).
    fn next(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        while let Some(c) = self.queue.first().copied() {
            match self.state(c) {
                State::Checking => return, // wait for the check
                State::Found(_) => {
                    self.queue.remove(0);
                }
                _ if c == Component::Claude => {
                    self.queue.remove(0);
                    cx.emit(ComponentsEvent::InstallClaude);
                }
                _ => {
                    self.queue.remove(0);
                    self.start(c, cx);
                    return;
                }
            }
        }
    }

    fn start(&mut self, c: Component, cx: &mut Context<Self>) {
        if self.busy {
            return; // a second click while one runs is ignored
        }
        self.busy = true;
        self.bytes.store(0, Ordering::Relaxed);
        self.cancel.store(false, Ordering::Relaxed);
        self.set(c, State::Downloading);
        cx.notify();
        let (bytes, cancel) = (self.bytes.clone(), self.cancel.clone());
        let task = cx.background_executor().spawn(async move {
            let b = bytes.clone();
            let r = download_and_unpack(c, &tools_dir(), &cancel, &move |n| b.store(n, Ordering::Relaxed));
            // The boards Arduino needs, with ZeusCode's own arduino-cli config.
            r.and_then(|()| {
                if c == Component::Arduino {
                    reapply_path();
                    bytes.store(u64::MAX, Ordering::Relaxed); // "installing the boards"
                    zeus_board::ensure_cores(&SystemRunner::default(), &board_data_dir()).map_err(|e| e.to_string())
                } else {
                    Ok(())
                }
            })
        });
        // Repaint the progress while it runs.
        cx.spawn(async move |this, cx| {
            let mut task = Some(task);
            loop {
                cx.background_executor().timer(Duration::from_millis(300)).await;
                let pending = task.as_ref().expect("task kept until done");
                if !pending.is_ready() {
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                    continue;
                }
                let result = task.take().expect("task kept until done").await;
                let _ = this.update(cx, |this, cx| {
                    this.busy = false;
                    match result {
                        Ok(()) => {
                            reapply_path();
                            this.set(c, State::Missing);
                            cx.emit(ComponentsEvent::Installed(c));
                        }
                        Err(e) if e == "cancelled" => this.set(c, State::Missing),
                        Err(e) if e == "hash" => this.set(c, State::Failed(t(LANG, "comp.hash"))),
                        Err(e) => {
                            zeus_core::log::line(&format!("componentes: {} falló: {e}", c.id()));
                            this.set(c, State::Failed(e));
                        }
                    }
                    this.recheck(cx);
                    cx.notify();
                });
                return;
            }
        })
        .detach();
    }

    fn row(&self, c: Component, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (status, color) = match self.state(c) {
            State::Checking => (t(LANG, "comp.checking"), theme.muted_foreground),
            State::Found(p) => (format!("✓ {}", p.display()), theme.green),
            State::Missing => (t(LANG, "comp.missing"), theme.warning),
            State::Downloading => {
                let b = self.bytes.load(Ordering::Relaxed);
                let text = if b == u64::MAX { t(LANG, "comp.cores") } else { tf(LANG, "comp.downloading", &[("mb", &(b / 1_048_576).to_string())]) };
                (text, theme.yellow)
            }
            State::Failed(e) => (tf(LANG, "comp.failed", &[("msg", e)]), theme.red),
        };
        let action: AnyElement = match self.state(c) {
            State::Downloading => Button::new(("comp-cancel", c as usize)).xsmall().ghost().label(t(LANG, "comp.cancel")).on_click(cx.listener(|this, _, _, _| this.cancel.store(true, Ordering::Relaxed))).into_any_element(),
            State::Missing | State::Failed(_) if c == Component::Claude => Button::new(("comp-claude", c as usize))
                .xsmall()
                .primary()
                .label(t(LANG, "comp.claude_install"))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(ComponentsEvent::InstallClaude)))
                .into_any_element(),
            State::Missing | State::Failed(_) => Button::new(("comp-dl", c as usize))
                .xsmall()
                .primary()
                .label(t(LANG, "comp.download"))
                .disabled(self.busy)
                .on_click(cx.listener(move |this, _, _, cx| this.start(c, cx)))
                .into_any_element(),
            _ => div().into_any_element(),
        };
        h_flex()
            .px_4()
            .py_3()
            .gap_3()
            .border_b_1()
            .border_color(theme.border)
            .child(v_flex().flex_1().min_w_0().gap_1().child(div().text_sm().text_color(theme.foreground).child(label(c))).child(div().text_xs().text_color(color).overflow_hidden().text_ellipsis().whitespace_nowrap().child(status)))
            .child(action)
    }
}

impl Render for ComponentsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let rows: Vec<AnyElement> = Component::ALL.iter().map(|c| self.row(*c, cx).into_any_element()).collect();
        v_flex()
            .size_full()
            .bg(theme.background)
            .child(
                h_flex()
                    .px_4()
                    .py_3()
                    .gap_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(div().flex_1().text_base().font_weight(FontWeight::SEMIBOLD).text_color(theme.foreground).child(t(LANG, "comp.title")))
                    .child(Button::new("comp-close").ghost().xsmall().label("✕").on_click(cx.listener(|_, _, _, cx| cx.emit(ComponentsEvent::Close)))),
            )
            .child(div().px_4().py_2().text_xs().text_color(theme.muted_foreground).child(t(LANG, "comp.hint")))
            .children(rows)
            .children(self.practices.clone().map(|(name, list)| {
                let missing: Vec<&'static str> = list.iter().filter(|p| !p.ok).map(|p| p.key).collect();
                v_flex()
                    .px_4()
                    .pt_4()
                    .gap_1()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(theme.foreground).child(tf(LANG, "practices.title", &[("project", &name)])))
                    .children(list.iter().map(|p| {
                        h_flex()
                            .gap_2()
                            .text_size(px(12.5))
                            .child(div().text_color(if p.ok { theme.green } else { theme.warning }).child(if p.ok { "✓" } else { "✗" }))
                            .child(div().text_color(theme.secondary_foreground).child(t(LANG, p.key)))
                    }))
                    .when(!missing.is_empty(), |d| {
                        d.child(h_flex().pt_1().child(Button::new("practices-fix").small().primary().label(t(LANG, "practices.fix")).on_click(cx.listener(move |_, _, _, cx| cx.emit(ComponentsEvent::FixPractices(missing.clone()))))))
                    })
            }))
    }
}
