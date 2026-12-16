//! "Conectar con GitHub": the missing steps, each with its real command and
//! "Correr en la terminal" / "Copiar", so nobody has to search how to log in or link a repo.
//! ZeusCode never sees tokens: `gh` or Git Credential Manager do the login in the visible terminal.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable as _, Sizable};
use gpui_kit::*;
use zeus_core::{t, tf, Lang, SystemRunner};
use zeus_git::{
    connect_state, first_push_command, folder_is_empty, identity_command, in_folder, init_command, login_command, remote_command, ConnectState, ConnectStep,
    RemoteChoice,
};

const LANG: Lang = Lang::Es;
const GH_INSTALL_URL: &str = "https://cli.github.com";

pub enum ConnectEvent {
    /// Write this line in the terminal and press Enter.
    Run(String),
    Close,
}

impl EventEmitter<ConnectEvent> for ConnectCard {}

pub struct ConnectCard {
    root: Option<PathBuf>,
    /// `None` while checking.
    state: Option<ConnectState>,
    name: Entity<InputState>,
    email: Entity<InputState>,
    repo_name: Entity<InputState>,
    url: Entity<InputState>,
    existing: bool,
    public: bool,
    /// The integrated terminal is Git Bash; otherwise "Correr" is off (the commands are bash).
    bash: bool,
    /// Bumped on every check so a late answer never overwrites a newer one.
    generation: u64,
    _subs: Vec<Subscription>,
}

fn valid_remote_url(u: &str) -> bool {
    let u = u.trim();
    (u.starts_with("https://") || u.starts_with("git@")) && u.len() > 10 && !u.contains(char::is_whitespace)
}

impl ConnectCard {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = |key: &str, window: &mut Window, cx: &mut Context<Self>| {
            let ph = t(LANG, key);
            cx.new(|cx| InputState::new(window, cx).placeholder(ph))
        };
        let name = input("git.identity_name", window, cx);
        let email = input("git.identity_email", window, cx);
        let repo_name = input("git.connect.remote.name_ph", window, cx);
        let url = input("git.connect.remote.url_ph", window, cx);
        // Commands are rebuilt from what the user types, so repaint on every change.
        let subs = [&name, &email, &repo_name, &url]
            .into_iter()
            .map(|e| {
                cx.subscribe(e, |_, _, ev: &InputEvent, cx| {
                    if matches!(ev, InputEvent::Change) {
                        cx.notify();
                    }
                })
            })
            .collect();
        ConnectCard { root: None, state: None, name, email, repo_name, url, existing: false, public: false, bash: crate::ui::terminal_view::terminal_is_bash(), generation: 0, _subs: subs }
    }

    /// Opens on `root` and checks which steps are missing (in the background).
    pub fn check(&mut self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let changed = self.root.as_ref() != Some(&root);
        self.root = Some(root.clone());
        self.state = None;
        self.generation += 1;
        let generation = self.generation;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let st = cx.background_executor().spawn(async move { connect_state(&SystemRunner::default(), &root) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.generation != generation {
                    return;
                }
                this.prefill(&st, changed, window, cx);
                // Once connected it stays saying so (Juan): the card closes only with ×.
                this.state = Some(st);
                cx.notify();
            });
        })
        .detach();
    }

    /// Fills the forms with what git already knows, without overwriting what the user typed.
    fn prefill(&mut self, st: &ConnectState, folder_changed: bool, window: &mut Window, cx: &mut Context<Self>) {
        let ConnectState::Steps(steps) = st else { return };
        for s in steps {
            match s {
                ConnectStep::Identity { name, email } => {
                    if self.name.read(cx).value().is_empty() && !name.is_empty() {
                        let v = name.clone();
                        self.name.update(cx, |i, cx| i.set_value(v, window, cx));
                    }
                    if self.email.read(cx).value().is_empty() && !email.is_empty() {
                        let v = email.clone();
                        self.email.update(cx, |i, cx| i.set_value(v, window, cx));
                    }
                }
                ConnectStep::Remote { suggested_name } if folder_changed || self.repo_name.read(cx).value().is_empty() => {
                    let v = suggested_name.clone();
                    self.repo_name.update(cx, |i, cx| i.set_value(v, window, cx));
                }
                _ => {}
            }
        }
    }

    /// Sends the command to the terminal, then checks again a bit later (the command needs time).
    fn run(&mut self, line: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        // Always in the project folder, whatever folder the terminal was left in.
        cx.emit(ConnectEvent::Run(in_folder(&root, &line)));
        cx.spawn_in(window, async move |this, cx| {
            for wait in [3, 12] {
                cx.background_executor().timer(Duration::from_secs(wait)).await;
                let r = root.clone();
                if this.update_in(cx, |this, window, cx| this.check(r, window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn command_block(&self, id: &'static str, cmd: Option<String>, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = cmd.is_some();
        let shown = cmd.clone().unwrap_or_else(|| t(LANG, "git.connect.fill_first"));
        let run_cmd = cmd.clone();
        let copy_cmd = cmd;
        v_flex()
            .gap_1()
            .child(
                div()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(cx.theme().secondary)
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_xs()
                    .child(shown),
            )
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        Button::new((id, 0usize))
                            .primary()
                            .xsmall()
                            .label(t(LANG, "git.connect.run"))
                            .disabled(!enabled || !self.bash)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(c) = run_cmd.clone() {
                                    this.run(c, window, cx);
                                }
                            })),
                    )
                    .child(
                        Button::new((id, 1usize))
                            .ghost()
                            .xsmall()
                            .label(t(LANG, "git.connect.copy"))
                            .disabled(!enabled)
                            .on_click(move |_, _, cx| {
                                if let Some(c) = copy_cmd.clone() {
                                    cx.write_to_clipboard(ClipboardItem::new_string(c));
                                }
                            }),
                    ),
            )
    }

    fn render_step(&self, n: usize, step: &ConnectStep, cx: &mut Context<Self>) -> AnyElement {
        let key = match step {
            ConnectStep::Init => "init",
            ConnectStep::Identity { .. } => "identity",
            ConnectStep::Login { .. } => "login",
            ConnectStep::Remote { .. } => "remote",
            ConnectStep::FirstPush { .. } => "push",
        };
        let head = v_flex()
            .child(div().text_sm().child(format!("{n}. {}", t(LANG, &format!("git.connect.{key}.title")))))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(t(LANG, &format!("git.connect.{key}.why"))));
        let body: AnyElement = match step {
            ConnectStep::Init => {
                let empty = self.root.as_deref().is_some_and(folder_is_empty);
                v_flex()
                    .gap_1()
                    .children(empty.then(|| div().text_xs().text_color(cx.theme().muted_foreground).child(t(LANG, "git.connect.init.readme"))))
                    .child(self.command_block("cmd-init", Some(init_command(empty)), cx))
                    .into_any_element()
            }
            ConnectStep::Identity { .. } => {
                let name = self.name.read(cx).value().trim().to_string();
                let email = self.email.read(cx).value().trim().to_string();
                let cmd = (!name.is_empty() && email.contains('@')).then(|| identity_command(&name, &email));
                v_flex()
                    .gap_1()
                    .child(Input::new(&self.name).small())
                    .child(Input::new(&self.email).small())
                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child(t(LANG, "git.identity_note")))
                    .child(self.command_block("cmd-identity", cmd, cx))
                    .into_any_element()
            }
            ConnectStep::Login { gh_installed: true } => self.command_block("cmd-login", Some(login_command().to_string()), cx).into_any_element(),
            ConnectStep::Login { gh_installed: false } => v_flex()
                .gap_1()
                .child(div().text_xs().child(t(LANG, "git.connect.login.no_gh")))
                .child(
                    Button::new("gh-install")
                        .link()
                        .xsmall()
                        .label(t(LANG, "git.connect.login.install"))
                        .on_click(|_, _, cx| cx.open_url(GH_INSTALL_URL)),
                )
                .into_any_element(),
            ConnectStep::Remote { .. } => {
                let tab = |id: &'static str, label: String, active: bool| {
                    let b = Button::new(id).xsmall().label(label);
                    if active {
                        b.primary()
                    } else {
                        b.ghost()
                    }
                };
                let choice_row = h_flex()
                    .gap_1()
                    .child(
                        tab("remote-create", t(LANG, "git.connect.remote.create"), !self.existing)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.existing = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        tab("remote-existing", t(LANG, "git.connect.remote.existing"), self.existing)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.existing = true;
                                cx.notify();
                            })),
                    );
                let (form, cmd): (AnyElement, Option<String>) = if self.existing {
                    let url = self.url.read(cx).value().trim().to_string();
                    let cmd = valid_remote_url(&url).then(|| remote_command(&RemoteChoice::Existing { url }, ""));
                    (Input::new(&self.url).small().into_any_element(), cmd)
                } else {
                    let name = self.repo_name.read(cx).value().trim().to_string();
                    let ok = !name.is_empty() && !name.contains(char::is_whitespace);
                    let cmd = ok.then(|| remote_command(&RemoteChoice::Create { public: self.public }, &name));
                    let public = self.public;
                    let form = v_flex()
                        .gap_1()
                        .child(Input::new(&self.repo_name).small())
                        .child(
                            Button::new("remote-public")
                                .ghost()
                                .xsmall()
                                .label(format!("{} {}", if public { "☑" } else { "☐" }, t(LANG, "git.connect.remote.public")))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.public = !this.public;
                                    cx.notify();
                                })),
                        )
                        .into_any_element();
                    (form, cmd)
                };
                v_flex().gap_1().child(choice_row).child(form).child(self.command_block("cmd-remote", cmd, cx)).into_any_element()
            }
            ConnectStep::FirstPush { branch } => self.command_block("cmd-push", Some(first_push_command(branch)), cx).into_any_element(),
        };
        v_flex().gap_1().py_1().border_t_1().border_color(cx.theme().border).child(head).child(body).into_any_element()
    }
}

impl Render for ConnectCard {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let header = h_flex()
            .gap_1()
            .child(div().flex_1().text_sm().child(t(LANG, "git.connect.open")))
            .child(
                Button::new("connect-recheck")
                    .ghost()
                    .xsmall()
                    .label(t(LANG, "git.connect.recheck"))
                    .disabled(self.state.is_none())
                    .on_click(cx.listener(|this, _, window, cx| {
                        if let Some(r) = this.root.clone() {
                            // A `gh` installed while ZeusCode runs shows up without restarting.
                            zeus_core::job::refresh_path();
                            this.check(r, window, cx);
                        }
                    })),
            )
            .child(Button::new("connect-close").ghost().xsmall().label("×").on_click(cx.listener(|_, _, _, cx| cx.emit(ConnectEvent::Close))));
        let body: AnyElement = match &self.state {
            None => div().text_xs().text_color(cx.theme().muted_foreground).child(t(LANG, "git.connect.checking")).into_any_element(),
            Some(ConnectState::Connected { url }) => div()
                .text_sm()
                .text_color(cx.theme().success)
                .child(tf(LANG, "git.connect.connected", &[("url", url)]))
                .into_any_element(),
            Some(ConnectState::Steps(steps)) => {
                let steps = steps.clone();
                let note = (!self.bash).then(|| div().text_xs().text_color(cx.theme().warning).child(t(LANG, "git.connect.needs_bash")));
                v_flex()
                    .children(note)
                    .children(steps.iter().enumerate().map(|(i, s)| self.render_step(i + 1, s, cx)))
                    .into_any_element()
            }
        };
        v_flex().m_2().p_2().gap_1().border_1().border_color(cx.theme().border).rounded_md().child(header).child(body)
    }
}
