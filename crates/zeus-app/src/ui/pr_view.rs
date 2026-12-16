//! 🔀 Asistente de PR (git + the official `gh`): the target branch, what goes in (commits and
//! files), an editable title and description built from the commits, Borrador, and Crear PR.
use std::path::PathBuf;
use std::process::Command;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable as _, Sizable};
use gpui_kit::*;
use zeus_core::{t, tf, Lang, SystemRunner};

use crate::model::pr::{issue_key, pr_body, pr_title, suggested_base};

const LANG: Lang = Lang::Es;

pub enum PrEvent {
    Created(String),
    Close,
}

impl EventEmitter<PrEvent> for PrView {}

pub struct PrView {
    root: PathBuf,
    branch: String,
    branches: Vec<String>,
    base: Option<String>,
    commits: Vec<String>,
    files: Vec<String>,
    title: Entity<InputState>,
    body: Entity<TextareaState>,
    draft: bool,
    working: bool,
    error: Option<String>,
}

fn run(root: &PathBuf, exe: &str, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(exe);
    cmd.args(args).current_dir(root);
    zeus_core::no_console_window(&mut cmd);
    let out = cmd.output().map_err(|e| format!("{exe}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

impl PrView {
    pub fn new(root: PathBuf, branch: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let title = cx.new(|cx| InputState::new(window, cx));
        let body = cx.new(|cx| TextareaState::new(window, cx).auto_grow(6, 14));
        let mut v = PrView { root, branch, branches: Vec::new(), base: None, commits: Vec::new(), files: Vec::new(), title, body, draft: false, working: false, error: None };
        v.load_branches(window, cx);
        v
    }

    fn load_branches(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.root.clone();
        let current = self.branch.clone();
        cx.spawn_in(window, async move |this, cx| {
            let list = cx.background_executor().spawn(async move { zeus_git::branches(&SystemRunner::default(), &root).map(|b| b.local).unwrap_or_default() }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.base = suggested_base(&list, &current);
                this.branches = list.into_iter().filter(|b| *b != current).collect();
                this.load_changes(window, cx);
            });
        })
        .detach();
    }

    /// Commits and files that go in against the chosen base; refills title and description.
    fn load_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(base) = self.base.clone() else { return };
        let root = self.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (commits, files) = cx
                .background_executor()
                .spawn(async move {
                    let range = format!("{base}..HEAD");
                    let commits: Vec<String> = run(&root, "git", &["log", "--format=%s", &range]).unwrap_or_default().lines().map(str::to_string).collect();
                    let tri = format!("{base}...HEAD");
                    let files: Vec<String> = run(&root, "git", &["diff", "--name-only", &tri]).unwrap_or_default().lines().map(str::to_string).collect();
                    (commits, files)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                let issue = issue_key(&this.branch);
                let title = pr_title(&this.branch, &commits);
                let body = format!("{}\n## Cómo probarlo\n\n- \n", pr_body(&commits, issue.as_deref()));
                this.title.update(cx, |i, cx| i.set_value(title, window, cx));
                this.body.update(cx, |i, cx| i.set_value(body, window, cx));
                this.commits = commits;
                this.files = files;
                cx.notify();
            });
        })
        .detach();
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(base) = self.base.clone() else { return };
        let (root, branch, draft) = (self.root.clone(), self.branch.clone(), self.draft);
        let title = self.title.read(cx).value().trim().to_string();
        let body = self.body.read(cx).value().to_string();
        if title.is_empty() {
            return;
        }
        self.working = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    run(&root, "git", &["push", "-u", "origin", &branch])?;
                    let body_file = std::env::temp_dir().join(format!("zeus-pr-{}.md", std::process::id()));
                    std::fs::write(&body_file, body).map_err(|e| e.to_string())?;
                    let bf = body_file.to_string_lossy().to_string();
                    let mut args = vec!["pr", "create", "--base", base.as_str(), "--head", branch.as_str(), "--title", title.as_str(), "--body-file", bf.as_str()];
                    if draft {
                        args.push("--draft");
                    }
                    let out = run(&root, "gh", &args);
                    let _ = std::fs::remove_file(&body_file);
                    let out = out?;
                    Ok::<String, String>(out.lines().rfind(|l| l.starts_with("http")).unwrap_or(&out).to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.working = false;
                match result {
                    Ok(url) => cx.emit(PrEvent::Created(url)),
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for PrView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let view = cx.entity();
        let branches = self.branches.clone();
        let base_label = self.base.clone().unwrap_or_else(|| t(LANG, "pr.no_base"));
        let base_menu = Button::new("pr-base").small().ghost().label(format!("→ {base_label} ▾")).dropdown_menu(move |menu, _, _| {
            let mut menu = menu;
            for b in branches.iter() {
                let (v, name) = (view.clone(), b.clone());
                menu = menu.item(PopupMenuItem::new(b.clone()).on_click(move |_, window, cx| {
                    v.update(cx, |this, cx| {
                        this.base = Some(name.clone());
                        this.load_changes(window, cx);
                    });
                }));
            }
            menu
        });
        let section = |s: String| div().pt_2().text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(theme.muted_foreground).child(s.to_uppercase());
        v_flex()
            .id("pr-view")
            .size_full()
            .overflow_y_scroll()
            .p_4()
            .gap_2()
            .bg(theme.background)
            .child(
                h_flex()
                    .gap_2()
                    .child(div().text_base().font_weight(FontWeight::SEMIBOLD).text_color(theme.foreground).child(t(LANG, "pr.title")))
                    .child(div().text_sm().font_family(theme.mono_font_family.clone()).text_color(theme.cyan).child(self.branch.clone()))
                    .child(base_menu)
                    .child(div().flex_1())
                    .child(Button::new("pr-close").xsmall().ghost().label("✕").on_click(cx.listener(|_, _, _, cx| cx.emit(PrEvent::Close)))),
            )
            .child(section(tf(LANG, "pr.commits", &[("n", &self.commits.len().to_string())])))
            .children(self.commits.iter().take(12).map(|c| div().text_size(px(12.)).text_color(theme.secondary_foreground).child(format!("• {c}"))))
            .children((self.commits.len() > 12).then(|| div().text_size(px(11.5)).text_color(theme.muted_foreground).child(tf(LANG, "pr.more", &[("n", &(self.commits.len() - 12).to_string())]))))
            .child(section(tf(LANG, "pr.files", &[("n", &self.files.len().to_string())])))
            .children(self.files.iter().take(12).map(|f| div().text_size(px(11.5)).font_family(theme.mono_font_family.clone()).text_color(theme.muted_foreground).child(f.clone())))
            .child(section(t(LANG, "pr.message")))
            .child(Input::new(&self.title).small())
            .child(Textarea::new(&self.body).small())
            .child(
                h_flex()
                    .gap_2()
                    .pt_2()
                    .child(
                        Button::new("pr-draft")
                            .small()
                            .ghost()
                            .label(if self.draft { format!("☑ {}", t(LANG, "pr.draft")) } else { format!("☐ {}", t(LANG, "pr.draft")) })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.draft = !this.draft;
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1())
                    .child(Button::new("pr-create").small().primary().label(if self.working { t(LANG, "pr.creating") } else { t(LANG, "pr.create") }).disabled(self.working || self.base.is_none() || self.commits.is_empty()).on_click(cx.listener(|this, _, window, cx| this.create(window, cx)))),
            )
            .children(self.error.clone().map(|e| div().text_xs().text_color(theme.red).child(e)))
            .child(div().pt_1().text_size(px(11.)).text_color(theme.muted_foreground).child(t(LANG, "pr.cmd_hint")))
    }
}
