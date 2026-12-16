//! "Nuevo proyecto" form (center): Next.js or React (Vite), name, folder and options; it shows the
//! real commands before running them, and the workspace runs them in the output panel.

use std::path::{Path, PathBuf};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable as _, Selectable as _, Sizable};
use gpui_kit::*;
use zeus_core::{t, Lang};

use crate::model::new_project::{commands, validate, Kind, NewProject};

const LANG: Lang = Lang::Es;
const NODE_URL: &str = "https://nodejs.org";

pub enum NewProjectEvent {
    Create(NewProject),
    Close,
}

impl EventEmitter<NewProjectEvent> for NewProjectForm {}

/// Whether `node` is on PATH (checked once, when the form opens).
pub fn node_on_path() -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("node.exe").is_file() || d.join("node").is_file()))
}

pub struct NewProjectForm {
    p: NewProject,
    name: Entity<InputState>,
    parent: Entity<InputState>,
    has_node: bool,
    /// ▶ is running something: creating would stop it, so Crear waits.
    busy: bool,
    /// What `validate` said last; worked out off the UI thread (a network folder can be slow).
    problem: Option<&'static str>,
    checking: u64,
    _subs: Vec<Subscription>,
}

impl NewProjectForm {
    pub fn new(default_parent: PathBuf, busy: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("mi-app"));
        let parent = cx.new(|cx| InputState::new(window, cx).default_value(default_parent.to_string_lossy().to_string()));
        let mut subs = Vec::new();
        for input in [&name, &parent] {
            subs.push(cx.subscribe_in(input, window, |this, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.sync(cx);
                }
            }));
        }
        let p = NewProject { name: String::new(), parent: default_parent, ..NewProject::default() };
        name.update(cx, |s, cx| s.focus(window, cx));
        let mut form = NewProjectForm { p, name, parent, has_node: node_on_path(), busy, problem: Some("newp.invalid_name"), checking: 0, _subs: subs };
        form.check_later(cx);
        form
    }

    pub fn set_busy(&mut self, busy: bool, cx: &mut Context<Self>) {
        if self.busy != busy {
            self.busy = busy;
            cx.notify();
        }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        self.p.name = self.name.read(cx).value().trim().to_string();
        self.p.parent = PathBuf::from(self.parent.read(cx).value().trim());
        self.check_later(cx);
        cx.notify();
    }

    /// Validates the current values in the background; an older answer never replaces a newer one.
    fn check_later(&mut self, cx: &mut Context<Self>) {
        self.checking += 1;
        let ticket = self.checking;
        let p = self.p.clone();
        cx.spawn(async move |this, cx| {
            let problem = cx.background_executor().spawn(async move { validate(&p).err() }).await;
            let _ = this.update(cx, |this, cx| {
                if this.checking == ticket {
                    this.problem = problem;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn pick_parent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(mut v))) = paths.await {
                if let Some(dir) = v.pop() {
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.parent.update(cx, |s, cx| s.set_value(dir.to_string_lossy().to_string(), window, cx));
                        this.sync(cx);
                    });
                }
            }
        })
        .detach();
    }

    fn check(&self, id: &'static str, key: &str, on: bool, set: fn(&mut NewProject, bool), cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        Checkbox::new(id).label(t(LANG, key)).checked(on).on_click(move |v, _, cx| {
            let v = *v;
            view.update(cx, |this, cx| {
                set(&mut this.p, v);
                cx.notify();
            })
        })
    }
}

fn kind_button(id: &'static str, label: String, on: bool) -> Button {
    let b = Button::new(id).small().label(label).selected(on);
    if on {
        b.primary()
    } else {
        b.outline()
    }
}

impl Render for NewProjectForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let problem = self.problem;
        let show_problem = problem.is_some() && !self.p.name.is_empty();
        let can_create = problem.is_none() && self.has_node && !self.busy;
        let cmd_text = commands(&self.p).join(" && ");
        let theme = cx.theme().clone();
        let next = self.p.kind == Kind::Next;
        let label = |k: &str| div().text_xs().text_color(theme.muted_foreground).child(t(LANG, k));
        let mut options = h_flex().gap_4().flex_wrap()
            .child(self.check("np-ts", "newp.ts", self.p.ts, |p, v| p.ts = v, cx))
            .child(self.check("np-tw", "newp.tailwind", self.p.tailwind, |p, v| p.tailwind = v, cx))
            .child(self.check("np-eslint", "newp.eslint", self.p.eslint, |p, v| p.eslint = v, cx));
        if next {
            options = options
                .child(self.check("np-app", "newp.app_router", self.p.app_router, |p, v| p.app_router = v, cx))
                .child(self.check("np-src", "newp.src_dir", self.p.src_dir, |p, v| p.src_dir = v, cx));
        }
        let view = cx.entity();
        let templates = h_flex().gap_1().flex_wrap().children(crate::model::new_project::Template::ALL.into_iter().map(|tpl| {
            let on = self.p.template == tpl;
            let v = view.clone();
            Button::new(("np-tpl", tpl as usize)).small().when(on, |b| b.primary()).when(!on, |b| b.ghost()).label(t(LANG, tpl.key())).on_click(move |_, _, cx| {
                v.update(cx, |this, cx| {
                    this.p.template = tpl;
                    cx.notify();
                });
            })
        }));
        options = options.child(v_flex().w_full().gap_1().child(label("newp.template")).child(templates));
        v_flex()
            .size_full()
            .p_4()
            .gap_3()
            .max_w(px(720.))
            .child(
                h_flex()
                    .justify_between()
                    .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(t(LANG, "newp.title")))
                    .child(Button::new("np-close").ghost().xsmall().label("×").on_click(cx.listener(|_, _, _, cx| cx.emit(NewProjectEvent::Close)))),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(kind_button("np-next", t(LANG, "newp.kind_next"), next).on_click(cx.listener(|this, _, _, cx| {
                        this.p.kind = Kind::Next;
                        cx.notify();
                    })))
                    .child(kind_button("np-vite", t(LANG, "newp.kind_vite"), !next).on_click(cx.listener(|this, _, _, cx| {
                        this.p.kind = Kind::Vite;
                        cx.notify();
                    }))),
            )
            .child(v_flex().gap_1().child(label("newp.name")).child(Input::new(&self.name).small()))
            .children(show_problem.then(|| div().text_xs().text_color(theme.danger).child(t(LANG, problem.unwrap_or("newp.invalid_name")))))
            .child(
                v_flex().gap_1().child(label("newp.parent")).child(
                    h_flex()
                        .gap_1()
                        .child(div().flex_1().child(Input::new(&self.parent).small()))
                        .child(Button::new("np-pick").small().outline().label(t(LANG, "newp.pick")).on_click(cx.listener(|this, _, window, cx| this.pick_parent(window, cx)))),
                ),
            )
            .child(options)
            .child(
                v_flex()
                    .gap_1()
                    .child(label("newp.command"))
                    .child(div().p_2().rounded_md().bg(theme.muted).font_family(theme.mono_font_family.clone()).text_xs().child(cmd_text)),
            )
            .children((!self.has_node).then(|| {
                h_flex()
                    .gap_2()
                    .text_xs()
                    .text_color(theme.warning)
                    .child(t(LANG, "newp.need_node"))
                    .child(Button::new("np-node").xsmall().link().label(NODE_URL).on_click(|_, _, cx| cx.open_url(NODE_URL)))
            }))
            .children(self.busy.then(|| div().text_xs().text_color(theme.warning).child(t(LANG, "newp.busy"))))
            .child(
                h_flex()
                    .gap_2()
                    .child(Button::new("np-create").primary().small().label(t(LANG, "newp.create")).disabled(!can_create).on_click(cx.listener(|this, _, _, cx| {
                        // the button is only enabled once the background check said these values are fine
                        if this.problem.is_none() {
                            cx.emit(NewProjectEvent::Create(this.p.clone()));
                        }
                    })))
                    .child(Button::new("np-cancel").small().ghost().label(t(LANG, "newp.cancel")).on_click(cx.listener(|_, _, _, cx| cx.emit(NewProjectEvent::Close)))),
            )
    }
}

/// Where a new project goes by default: next to the open project, or in Documents.
pub fn default_parent(root: Option<&Path>) -> PathBuf {
    if let Some(parent) = root.and_then(Path::parent) {
        return parent.to_path_buf();
    }
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let docs = home.join("Documents");
    if docs.is_dir() {
        docs
    } else {
        home
    }
}
