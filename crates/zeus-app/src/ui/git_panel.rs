//! Git tab: changes, stage/unstage, commit, pull/push (cancellable) and recent history.
//! Every git command runs off the UI thread.

use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable as _, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::*;
use zeus_core::{kill_tree, no_console_window, t, tf, CmdOutput, CommandRunner as _, Lang, SystemRunner};
use zeus_git::{
    branches, create_branch, switch_branch, valid_branch_name,
    activate_history, commit, commit_detail, error_for, is_repo, log, push_args, set_identity, stage, status, unstage, Commit, CommitDetail, FileChange,
    FileState, GitError, GitProblem, RepoStatus, GIT_ENV, Incoming, MergeKind, MergeState, Strategy, SyncResult,
};

use crate::ui::connect_card::{ConnectCard, ConnectEvent};

const LANG: Lang = Lang::Es;
const HISTORY: u32 = 50;
const REFRESH_EVERY: Duration = Duration::from_secs(5);
/// How often the panel asks the server what is new (a quiet `git fetch`, nothing is joined).
const FETCH_EVERY: Duration = Duration::from_secs(300);
/// Incoming commits shown before "y N más".
const INCOMING_SHOWN: usize = 8;

pub enum GitPanelEvent {
    OpenDiff { path: String, staged: bool },
    /// "Correr en la terminal" from the Connect to GitHub card.
    RunInTerminal(String),
    /// Click on a commit of the history: show what it changed.
    OpenCommit { hash: String },
    /// Another branch is checked out: the open files and the tree must be read again.
    BranchChanged,
    /// 🔀 Crear PR worked: its URL.
    PrCreated(String),
    /// 🔀 Open the PR assistant for the current branch.
    OpenPr(String),
    /// 🔀 The branch already has a PR: show it next to the code (its number).
    ShowPr(String),
    /// 🧠 A new chat with this request (resolve the PR's comments).
    AskAi(String),
    /// 📂 The branch is open in another folder (worktree): open that folder.
    OpenFolder(PathBuf),
    /// A file with conflicts: open it in the resolver.
    ResolveConflict { path: String, kind: MergeKind },
    /// What the incoming commits change in this file.
    OpenIncomingDiff(String),
    /// The join finished or was cancelled: close the resolver.
    MergeEnded,
}

impl EventEmitter<GitPanelEvent> for GitPanel {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Remote {
    Pull,
    Push,
}

/// What to retry once git knows the user's name and email.
#[derive(Clone, Copy)]
enum AfterIdentity {
    Commit,
    Activate,
}

pub struct GitPanel {
    root: Option<PathBuf>,
    is_repo: Option<bool>,
    status: RepoStatus,
    history: Vec<Commit>,
    /// URL of `origin`, shown as "✓ Conectado a …" while the repo is linked.
    origin: Option<String>,
    message: Entity<InputState>,
    name: Entity<InputState>,
    email: Entity<InputState>,
    identity_for: Option<AfterIdentity>,
    working: bool,
    remote: Option<(Remote, Arc<Mutex<Option<u32>>>)>,
    problem: Option<String>,
    connect: Entity<ConnectCard>,
    show_connect: bool,
    /// Commit details for the history tooltip, fetched on first hover.
    details: Arc<Mutex<HashMap<String, CommitDetail>>>,
    /// Local branches, for the branch menu.
    branches: Vec<String>,
    new_branch: Entity<InputState>,
    show_new_branch: bool,
    /// The PR of the current branch (from `gh`), and the branch it was looked up for.
    pr: Option<crate::model::pr_detail::PrDetail>,
    pr_branch: Option<String>,
    pr_comments_open: bool,
    /// Remote branches (`origin/…`) for the branch picker.
    remote_branches: Vec<String>,
    /// The repo's worktrees: a branch open in another folder cannot be switched to here.
    worktrees: Vec<zeus_git::Worktree>,
    /// The branch picker with its search box is open.
    branch_picker: bool,
    branch_query: Entity<InputState>,
    /// The project's e2e scripts (package.json), for "▶ e2e".
    e2e: Vec<String>,
    /// What the last fetch brought for the current branch (nothing is joined yet).
    incoming: Option<Incoming>,
    /// Files that would clash if joined now (`None`: unknown).
    predicted: Option<Vec<String>>,
    /// A merge/rebase waiting for the user, with its conflicts.
    merge: Option<MergeState>,
    /// Most conflicts seen in this join, for "resueltos x de y".
    merge_total: usize,
    /// How to join when both sides have commits.
    strategy: Strategy,
    /// When the last fetch (quiet or not) finished.
    last_fetch: Option<std::time::Instant>,
    quiet_fetching: bool,
    /// Right after opening a project: a join left half done (earlier session) opens the resolver.
    announce_merge: bool,
    _subs: Vec<Subscription>,
}

/// `git remote get-url origin`, when the repo is linked.
fn origin_url(r: &SystemRunner, root: &std::path::Path) -> Option<String> {
    let args = ["remote".to_string(), "get-url".to_string(), "origin".to_string()];
    r.run_env("git", &args, Some(root), &GIT_ENV).ok().filter(|o| o.status == 0).map(|o| o.stdout.trim().to_string()).filter(|u| !u.is_empty())
}

/// Problems the Connect to GitHub card solves: it opens by itself when git reports one.
fn opens_connect(e: &GitError) -> bool {
    matches!(e, GitError::Problem(GitProblem::NotARepo | GitProblem::NoUpstream | GitProblem::AuthFailed, _))
}

/// "hace 5 minutos" from `%at` seconds.
pub fn relative_time(unix: &str, now: u64) -> String {
    let Ok(then) = unix.trim().parse::<u64>() else { return unix.to_string() };
    let s = now.saturating_sub(then);
    let (n, unit) = match s {
        0..=59 => return t(LANG, "git.when.now"),
        60..=3599 => (s / 60, "min"),
        3600..=86_399 => (s / 3600, "hour"),
        86_400..=2_591_999 => (s / 86_400, "day"),
        2_592_000..=31_535_999 => (s / 2_592_000, "month"),
        _ => (s / 31_536_000, "year"),
    };
    let key = format!("git.when.{unit}{}", if n == 1 { "" } else { "s" });
    tf(LANG, &key, &[("n", &n.to_string())])
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn kind_mark(f: &FileChange) -> &'static str {
    match f.state {
        FileState::Added => "A",
        FileState::Deleted => "D",
        FileState::Renamed { .. } => "R",
        FileState::Untracked => "U",
        FileState::Conflicted => "!",
        FileState::Modified => "M",
    }
}

fn runner() -> SystemRunner {
    SystemRunner::default()
}

impl GitPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(REFRESH_EVERY).await;
            let Ok(due) = this.update(cx, |this, _| this.is_repo == Some(true) && !this.working && this.remote.is_none()) else {
                break;
            };
            if due && this.update(cx, |this, cx| this.refresh(cx)).is_err() {
                break;
            }
        })
        .detach();
        // Every 5 minutes: ask the server what is new (never joins anything).
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(FETCH_EVERY).await;
            if this.update(cx, |this, cx| this.fetch_quiet(false, cx)).is_err() {
                break;
            }
        })
        .detach();
        let connect = cx.new(|cx| ConnectCard::new(window, cx));
        let branch_query = cx.new(|cx| InputState::new(window, cx).placeholder(t(LANG, "git.branch_search")));
        let subs = vec![cx.subscribe(&branch_query, |_, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        }), cx.subscribe(&connect, |this, _, ev: &ConnectEvent, cx| match ev {
            ConnectEvent::Run(line) => cx.emit(GitPanelEvent::RunInTerminal(line.clone())),
            ConnectEvent::Close => {
                this.show_connect = false;
                this.refresh(cx);
                cx.notify();
            }
        })];
        GitPanel {
            root: None,
            is_repo: None,
            status: RepoStatus::default(),
            history: Vec::new(),
            origin: None,
            message: cx.new(|cx| InputState::new(window, cx).placeholder(t(LANG, "git.commit_placeholder"))),
            name: cx.new(|cx| InputState::new(window, cx).placeholder(t(LANG, "git.identity_name"))),
            email: cx.new(|cx| InputState::new(window, cx).placeholder(t(LANG, "git.identity_email"))),
            identity_for: None,
            working: false,
            remote: None,
            problem: None,
            connect,
            show_connect: false,
            details: Arc::new(Mutex::new(HashMap::new())),
            branches: Vec::new(),
            new_branch: cx.new(|cx| InputState::new(window, cx).placeholder(t(LANG, "git.new_branch_placeholder"))),
            show_new_branch: false,
            pr: None,
            pr_branch: None,
            pr_comments_open: false,
            remote_branches: Vec::new(),
            worktrees: Vec::new(),
            branch_picker: false,
            branch_query,
            e2e: Vec::new(),
            incoming: None,
            predicted: None,
            merge: None,
            merge_total: 0,
            strategy: Strategy::Merge,
            last_fetch: None,
            quiet_fetching: false,
            announce_merge: false,
            _subs: subs,
        }
    }

    /// Shows the Connect to GitHub card and checks which steps are missing.
    pub fn open_connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        self.show_connect = true;
        self.connect.update(cx, |c, cx| c.check(root, window, cx));
        cx.notify();
    }

    pub fn set_root(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        self.root = Some(root);
        self.is_repo = None;
        self.status = RepoStatus::default();
        self.history.clear();
        self.problem = None;
        self.show_connect = false;
        self.incoming = None;
        self.predicted = None;
        self.merge = None;
        self.merge_total = 0;
        self.last_fetch = None;
        self.announce_merge = true;
        self.refresh(cx);
        self.fetch_quiet(true, cx);
    }

    /// "Git: traer cambios" from Ctrl+K: the same as the Traer button.
    pub fn bring(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.remote.is_none() && !self.working && self.merge.is_none() {
            self.start_remote(Remote::Pull, window, cx);
        }
    }

    /// A join is waiting for the user (conflicts), for the rest of the window.
    pub fn merge_state(&self) -> Option<&MergeState> {
        self.merge.as_ref()
    }

    /// Commits the server has that this branch does not (as of the last fetch).
    pub fn behind(&self) -> u32 {
        self.status.behind
    }

    /// Asks the server what is new, in the background and without any message (no network, no
    /// sign-in: nothing happens). `force`: even if it asked less than a minute ago.
    pub fn fetch_quiet(&mut self, force: bool, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        let recent = self.last_fetch.is_some_and(|t| t.elapsed() < Duration::from_secs(60));
        if self.quiet_fetching || self.remote.is_some() || self.working || self.is_repo == Some(false) || self.origin.is_none() && self.is_repo.is_some() || (recent && !force) {
            return;
        }
        self.quiet_fetching = true;
        cx.spawn(async move |this, cx| {
            let _ = cx.background_executor().spawn(async move { zeus_git::fetch(&runner(), &root) }).await;
            let _ = this.update(cx, |this, cx| {
                this.quiet_fetching = false;
                this.last_fetch = Some(std::time::Instant::now());
                this.refresh(cx);
            });
        })
        .detach();
    }

    /// Changed files, for the "Git (n)" tab.
    /// The changed files (relative to the project), for "tests of what changed".
    pub fn changed_paths(&self) -> Vec<String> {
        self.status.changes.iter().map(|c| c.path.clone()).collect()
    }

    pub fn count(&self) -> usize {
        self.status.changes.len()
    }

    /// The checked-out branch of the open project (`None` without a repo or with a detached HEAD).
    pub fn branch(&self) -> Option<String> {
        self.status.branch.clone()
    }

    /// Reloads status and history in the background.
    /// ⎇ The branch picker: a search box, then local branches and the remote-only ones (a click on
    /// one of those creates the local branch that follows it). ↻ fetches new ones from the remote.
    fn render_branch_picker(&self, current: Option<String>, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let query = self.branch_query.read(cx).value().to_string();
        let found = crate::model::branch_search::search_branches(&query, &self.branches, &self.remote_branches, 150);
        let total = self.branches.len() + self.remote_branches.len();
        v_flex()
            .mx_2()
            .mt_1()
            .p_1()
            .gap_1()
            .rounded(px(8.))
            .border_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .gap_1()
                    .child(div().flex_1().child(Input::new(&self.branch_query).small()))
                    .child(Button::new("git-fetch").ghost().xsmall().label("↻").tooltip(t(LANG, "git.fetch")).on_click(cx.listener(|this, _, window, cx| {
                        this.run_then_reload(|r, root| zeus_git::fetch(r, root), window, cx);
                    })))
                    .child(Button::new("git-picker-new").ghost().xsmall().label("＋").tooltip(t(LANG, "git.new_branch")).on_click(cx.listener(|this, _, window, cx| {
                        this.branch_picker = false;
                        this.show_new_branch = true;
                        this.new_branch.update(cx, |i, cx| i.focus(window, cx));
                        cx.notify();
                    }))),
            )
            .child(
                v_flex()
                    .id("git-picker-list")
                    .max_h(px(280.))
                    .overflow_y_scroll()
                    .children(found.iter().enumerate().map(|(i, (name, remote))| {
                        let is_current = current.as_deref() == Some(name.as_str());
                        let n = name.clone();
                        let elsewhere = self.root.as_deref().and_then(|here| crate::model::branch_search::open_elsewhere(name, &self.worktrees, here));
                        let place = elsewhere.as_ref().map(|p| tf(LANG, "git.open_in", &[("path", &p.to_string_lossy())]));
                        h_flex()
                            .id(("git-pick", i))
                            .px_2()
                            .py(px(3.))
                            .gap_2()
                            .rounded(px(4.))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.list_hover))
                            .child(div().w(px(12.)).text_xs().text_color(theme.green).child(if is_current { "✓" } else { "" }))
                            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(12.)).font_family(theme.mono_font_family.clone()).text_color(theme.foreground).child(name.clone()))
                            .when(*remote, |h| h.child(div().text_size(px(10.5)).text_color(theme.muted_foreground).child(t(LANG, "git.remote_tag"))))
                            .children(place.map(|p| div().max_w(px(150.)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(10.5)).text_color(theme.cyan).child(p)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.branch_picker = false;
                                match elsewhere.clone() {
                                    // git refuses one branch in two folders: open the folder where it lives.
                                    Some(folder) => cx.emit(GitPanelEvent::OpenFolder(folder)),
                                    None if !is_current => this.switch_to(n.clone(), window, cx),
                                    None => {}
                                }
                                cx.notify();
                            }))
                    })),
            )
            .child(div().px_2().text_size(px(10.5)).text_color(theme.muted_foreground).child(tf(LANG, "git.branch_count", &[("shown", &found.len().to_string()), ("total", &total.to_string())])))
            .into_any_element()
    }

    /// Under the branch: 💬 the PR's comments (they unfold), 📋 ask for a review, 🧠 resolve the
    /// comments with the AI and ▶ e2e (the project's scripts, or only the PR's specs).
    fn render_pr_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.pr.clone()?;
        let theme = cx.theme().clone();
        let n = d.comment_count();
        let open = self.pr_comments_open;
        let msg = crate::model::pr_detail::review_request_message(&d);
        let prompt = crate::model::pr_detail::resolve_comments_prompt(&d);
        let specs = crate::model::e2e::pr_e2e_specs(&d.files.iter().map(|f| f.0.clone()).collect::<Vec<_>>());
        let scripts = self.e2e.clone();
        let has_e2e = !scripts.is_empty() || !specs.is_empty();
        let view = cx.entity();
        let e2e_menu = Button::new("git-e2e").ghost().xsmall().label(t(LANG, "git.e2e")).dropdown_menu(move |menu, _, _| {
            let mut menu = menu;
            if !specs.is_empty() {
                let (v, line) = (view.clone(), crate::model::e2e::playwright_command(&specs));
                menu = menu.item(PopupMenuItem::new(tf(LANG, "git.e2e_pr", &[("n", &specs.len().to_string())])).on_click(move |_, _, cx| v.update(cx, |_, cx| cx.emit(GitPanelEvent::RunInTerminal(line.clone())))));
                menu = menu.separator();
            }
            for sc in scripts.iter() {
                let (v, line) = (view.clone(), format!("npm run {sc}"));
                menu = menu.item(PopupMenuItem::new(format!("npm run {sc}")).on_click(move |_, _, cx| v.update(cx, |_, cx| cx.emit(GitPanelEvent::RunInTerminal(line.clone())))));
            }
            menu
        });
        let mut comments: Vec<(String, String, String)> = Vec::new();
        for (who, state, text) in d.reviews.iter().filter(|r| !r.2.trim().is_empty()) {
            comments.push((format!("{who} · {state}"), String::new(), text.clone()));
        }
        for (who, place, text) in d.inline.iter() {
            comments.push((who.clone(), place.clone(), text.clone()));
        }
        for (who, text) in d.comments.iter() {
            comments.push((who.clone(), String::new(), text.clone()));
        }
        Some(
            v_flex()
                .mx_2()
                .mt_1()
                .p_2()
                .gap_1()
                .rounded(px(8.))
                .border_1()
                .border_color(theme.border)
                .child(
                    h_flex()
                        .gap_1()
                        .flex_wrap()
                        .child(Button::new("git-pr-comments").ghost().xsmall().label(format!("💬 {} {}", n, t(LANG, "git.comments"))).disabled(n == 0).on_click(cx.listener(|this, _, _, cx| {
                            this.pr_comments_open = !this.pr_comments_open;
                            cx.notify();
                        })))
                        .child(Button::new("git-pr-ask").ghost().xsmall().label(t(LANG, "git.ask_review")).on_click(move |_, window, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(msg.clone()));
                            window.push_notification(t(LANG, "git.ask_review_copied"), cx);
                        }))
                        .when(n > 0 && d.info.state == "OPEN", |h| {
                            h.child(Button::new("git-pr-ai").ghost().xsmall().label(t(LANG, "git.resolve_ai")).on_click(cx.listener(move |_, _, _, cx| cx.emit(GitPanelEvent::AskAi(prompt.clone())))))
                        })
                        .when(has_e2e, |h| h.child(e2e_menu)),
                )
                .when(open, |v| {
                    v.children(comments.into_iter().take(30).map(|(who, place, text)| {
                        v_flex()
                            .pt_1()
                            .child(h_flex().gap_2().child(div().text_size(px(11.5)).font_weight(FontWeight::BOLD).text_color(theme.foreground).child(who)).when(!place.is_empty(), |h| h.child(div().text_size(px(11.)).font_family(theme.mono_font_family.clone()).text_color(theme.cyan).child(place))))
                            .child(div().text_size(px(11.5)).text_color(theme.secondary_foreground).child(crate::model::linear::readable_description(&text).chars().take(600).collect::<String>()))
                    }))
                })
                .into_any_element(),
        )
    }

    /// Looks up the PR of the current branch (network: only when the branch changes or on ↻).
    pub fn refresh_pr(&mut self, cx: &mut Context<Self>) {
        let (Some(root), Some(branch)) = (self.root.clone(), self.status.branch.clone()) else { return };
        self.pr_branch = Some(branch.clone());
        cx.spawn(async move |this, cx| {
            let b = branch.clone();
            let pr = cx
                .background_executor()
                .spawn(async move {
                    let gh = |args: &[&str]| {
                        let mut cmd = std::process::Command::new("gh");
                        cmd.args(args).current_dir(&root);
                        zeus_core::no_console_window(&mut cmd);
                        cmd.output().ok().map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                    };
                    let e2e = std::fs::read_to_string(root.join("package.json")).map(|t| crate::model::e2e::e2e_scripts(&t)).unwrap_or_default();
                    let mut pr = gh(&["pr", "view", &b, "--json", crate::model::pr_detail::DETAIL_FIELDS]).and_then(|j| crate::model::pr_detail::parse_pr_detail(&j));
                    if let Some(d) = pr.as_mut() {
                        let path = format!("repos/{{owner}}/{{repo}}/pulls/{}/comments", d.info.number);
                        d.inline = gh(&["api", &path]).map(|j| crate::model::pr_detail::parse_inline_comments(&j)).unwrap_or_default();
                    }
                    (pr, e2e)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.status.branch.as_deref() == Some(branch.as_str()) {
                    (this.pr, this.e2e) = pr;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let r = runner();
                    if !is_repo(&r, &root) {
                        return (false, None, Ok((RepoStatus::default(), Vec::new(), (Vec::new(), Vec::new(), Vec::new()), (None, None, None))));
                    }
                    let st = status(&r, &root).and_then(|s| log(&r, &root, HISTORY).map(|l| (s, l)));
                    let local = branches(&r, &root).map(|b| b.local).unwrap_or_default();
                    let remote = zeus_git::remote_branches(&r, &root).unwrap_or_default();
                    let wts = zeus_git::worktrees(&r, &root).unwrap_or_default();
                    let merge = zeus_git::merge_state(&r, &root).ok().flatten();
                    let behind = st.as_ref().map(|(s, _)| s.behind).unwrap_or(0);
                    let inc = if merge.is_none() && behind > 0 { zeus_git::incoming(&r, &root).ok().flatten() } else { None };
                    let predicted = if inc.is_some() { zeus_git::predict_conflicts(&r, &root) } else { None };
                    let sync = (inc, predicted, merge);
                    (true, origin_url(&r, &root), st.map(|(s, l)| (s, l, (local, remote, wts), sync)))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (repo, origin, data) = result;
                this.is_repo = Some(repo);
                this.origin = origin;
                match data {
                    Ok((s, l, b, (inc, predicted, merge))) => {
                        this.status = s;
                        this.history = l;
                        (this.branches, this.remote_branches, this.worktrees) = b;
                        this.incoming = inc;
                        this.predicted = predicted;
                        let was_merging = this.merge.is_some();
                        match &merge {
                            Some(m) => this.merge_total = this.merge_total.max(m.conflicts.len()),
                            None => this.merge_total = 0,
                        }
                        this.merge = merge;
                        if was_merging && this.merge.is_none() {
                            cx.emit(GitPanelEvent::MergeEnded);
                        }
                        if std::mem::take(&mut this.announce_merge) && !was_merging {
                            if let Some(m) = &this.merge {
                                if let Some(first) = m.conflicts.first() {
                                    cx.emit(GitPanelEvent::ResolveConflict { path: first.clone(), kind: m.kind });
                                }
                            }
                        }
                        if this.status.branch != this.pr_branch {
                            this.refresh_pr(cx);
                        }
                    }
                    Err(e) => this.problem = Some(e.message(LANG)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Runs a local git action off the UI thread, then refreshes.
    fn run(
        &mut self,
        retry: Option<AfterIdentity>,
        op: impl FnOnce(&SystemRunner, &std::path::Path) -> Result<(), GitError> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.root.clone() else { return };
        self.working = true;
        self.problem = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move { op(&runner(), &root) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.working = false;
                match result {
                    Ok(()) => {
                        if matches!(retry, Some(AfterIdentity::Commit)) {
                            this.message.update(cx, |m, cx| m.set_value("", window, cx));
                        }
                    }
                    Err(GitError::IdentityMissing) | Err(GitError::Problem(GitProblem::NeedsIdentity, _)) => {
                        this.identity_for = retry;
                    }
                    Err(e) => {
                        if opens_connect(&e) {
                            this.open_connect(window, cx);
                        }
                        this.problem = Some(e.message(LANG));
                    }
                }
                this.refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Switches branch (git refuses, and says why, if local changes would be lost); then the editor reloads.
    fn switch_to(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.run_then_reload(move |r, root| switch_branch(r, root, &name), window, cx);
    }

    fn create_new_branch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.new_branch.read(cx).value().trim().to_string();
        if !valid_branch_name(&name) {
            self.problem = Some(GitError::BadBranchName.message(LANG));
            cx.notify();
            return;
        }
        self.show_new_branch = false;
        self.new_branch.update(cx, |i, cx| i.set_value("", window, cx));
        self.run_then_reload(move |r, root| create_branch(r, root, &name), window, cx);
    }

    /// Like `run`, but tells the workspace to re-read the files when it worked.
    fn run_then_reload(
        &mut self,
        op: impl FnOnce(&SystemRunner, &std::path::Path) -> Result<(), GitError> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.root.clone() else { return };
        self.working = true;
        self.problem = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move { op(&runner(), &root) }).await;
            let _ = this.update(cx, |this, cx| {
                this.working = false;
                match result {
                    Ok(()) => cx.emit(GitPanelEvent::BranchChanged),
                    Err(e) => this.problem = Some(e.message(LANG)),
                }
                this.refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_stage(&mut self, f: &FileChange, window: &mut Window, cx: &mut Context<Self>) {
        let paths = vec![f.path.clone()];
        if f.staged {
            self.run(None, move |r, d| unstage(r, d, &paths), window, cx);
        } else {
            self.run(None, move |r, d| stage(r, d, &paths), window, cx);
        }
    }

    fn stage_all(&mut self, staged: bool, window: &mut Window, cx: &mut Context<Self>) {
        let paths: Vec<String> = self.status.changes.iter().filter(|f| f.staged == staged).map(|f| f.path.clone()).collect();
        if paths.is_empty() {
            return;
        }
        if staged {
            self.run(None, move |r, d| unstage(r, d, &paths), window, cx);
        } else {
            self.run(None, move |r, d| stage(r, d, &paths), window, cx);
        }
    }

    fn do_commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let msg = self.message.read(cx).value().to_string();
        self.run(Some(AfterIdentity::Commit), move |r, d| commit(r, d, &msg), window, cx);
    }

    fn activate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run(Some(AfterIdentity::Activate), |r, d| activate_history(r, d), window, cx);
    }

    fn save_identity(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_string();
        let email = self.email.read(cx).value().trim().to_string();
        if name.is_empty() || !email.contains('@') {
            self.problem = Some(t(LANG, "git.identity_invalid"));
            cx.notify();
            return;
        }
        let then = self.identity_for.take();
        let msg = self.message.read(cx).value().to_string();
        self.run(
            then,
            move |r, d| {
                set_identity(r, d, &name, &email)?;
                match then {
                    Some(AfterIdentity::Commit) => commit(r, d, &msg),
                    Some(AfterIdentity::Activate) => activate_history(r, d),
                    None => Ok(()),
                }
            },
            window,
            cx,
        );
    }

    /// Pull/push as a process of its own so "Cancelar" can stop it (network or sign-in may hang).
    fn start_remote(&mut self, kind: Remote, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        let pid = Arc::new(Mutex::new(None));
        self.remote = Some((kind, pid.clone()));
        self.problem = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let args = match kind {
                        Remote::Push => push_args(&runner(), &root)?,
                        // Traer = fetch first (it may wait on the network: cancellable), then the
                        // join runs locally with the chosen strategy (`join_incoming`).
                        Remote::Pull => vec!["fetch".into(), "--prune".into()],
                    };
                    let mut cmd = Command::new("git");
                    cmd.arg("-c").arg("core.quotePath=false").args(&args).current_dir(&root);
                    cmd.envs(GIT_ENV.iter().copied()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
                    no_console_window(&mut cmd);
                    let mut child = cmd.spawn().map_err(|e| GitError::Failed(e.to_string()))?;
                    zeus_core::job::adopt(child.id());
                    *pid.lock().unwrap() = Some(child.id());
                    let mut stderr = String::new();
                    if let Some(mut e) = child.stderr.take() {
                        let _ = e.read_to_string(&mut stderr);
                    }
                    let code = child.wait().map(|s| s.code().unwrap_or(-1)).unwrap_or(-1);
                    let cancelled = pid.lock().unwrap().is_none();
                    if cancelled {
                        return Ok(true);
                    }
                    match error_for(&CmdOutput { status: code, stdout: String::new(), stderr }) {
                        Some(e) => Err(e),
                        None => Ok(false),
                    }
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.remote = None;
                match result {
                    Ok(true) => this.problem = Some(t(LANG, "git.cancelled")),
                    Ok(false) if kind == Remote::Pull => {
                        this.last_fetch = Some(std::time::Instant::now());
                        this.join_incoming(window, cx);
                        return;
                    }
                    Ok(false) => {}
                    Err(e) => {
                        // Push refused because the server has new work: show what comes.
                        if matches!(e, GitError::Problem(GitProblem::Rejected, _)) {
                            this.last_fetch = None;
                            this.fetch_quiet(true, cx);
                        }
                        if opens_connect(&e) {
                            this.open_connect(window, cx);
                        }
                        this.problem = Some(e.message(LANG));
                    }
                }
                this.refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// After the fetch: joins the upstream with the chosen strategy (local changes go aside and come
    /// back). Conflicts leave the join open and the first file opens in the resolver.
    fn join_incoming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        let strategy = self.strategy;
        self.working = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let r = runner();
                    // Nothing new after all (or no upstream): nothing to join.
                    if zeus_git::upstream(&r, &root)?.is_none() || status(&r, &root)?.behind == 0 {
                        return Ok(SyncResult::Done);
                    }
                    zeus_git::integrate(&r, &root, strategy)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.working = false;
                match result {
                    Ok(SyncResult::Done) => cx.emit(GitPanelEvent::BranchChanged),
                    Ok(SyncResult::Conflicts(files)) => {
                        cx.emit(GitPanelEvent::BranchChanged);
                        let kind = if strategy == Strategy::Rebase { MergeKind::Rebase } else { MergeKind::Merge };
                        this.merge_total = files.len();
                        if let Some(first) = files.first() {
                            cx.emit(GitPanelEvent::ResolveConflict { path: first.clone(), kind });
                        }
                    }
                    Err(e) => this.problem = Some(e.message(LANG)),
                }
                this.refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// "Terminar unión" (every conflict resolved) or "Cancelar unión" (all back as before).
    fn end_merge(&mut self, finish: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(root), Some(m)) = (self.root.clone(), self.merge.clone()) else { return };
        self.working = true;
        self.problem = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let kind = m.kind;
            let result = cx
                .background_executor()
                .spawn(async move {
                    let r = runner();
                    if finish {
                        zeus_git::finish_merge(&r, &root, kind)
                    } else {
                        zeus_git::abort_merge(&r, &root, kind).map(|_| SyncResult::Done)
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.working = false;
                match result {
                    Ok(SyncResult::Done) => {}
                    // A rebase goes commit by commit: the next one may clash too.
                    Ok(SyncResult::Conflicts(files)) => {
                        this.merge_total = files.len();
                        if let Some(first) = files.first() {
                            cx.emit(GitPanelEvent::ResolveConflict { path: first.clone(), kind });
                        }
                    }
                    Err(e) => this.problem = Some(e.message(LANG)),
                }
                cx.emit(GitPanelEvent::BranchChanged);
                this.refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Called by the resolver after it saved a file: read the state again.
    pub fn conflict_resolved(&mut self, cx: &mut Context<Self>) {
        self.refresh(cx);
    }

    /// ⚠ Uniendo: the files with conflicts, how many are done, Terminar / Cancelar.
    fn render_merge(&self, m: &MergeState, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let left = m.conflicts.len();
        let total = self.merge_total.max(left);
        let done = total - left;
        let upstream = self.status.upstream.clone().unwrap_or_else(|| "origin".into());
        let title = match m.kind {
            MergeKind::Merge => tf(LANG, "git.merge.title", &[("up", &upstream)]),
            MergeKind::Rebase => tf(LANG, "git.merge.title_rebase", &[("up", &upstream)]),
        };
        let kind = m.kind;
        let pct = if total == 0 { 1. } else { done as f32 / total as f32 };
        v_flex()
            .mx_2()
            .mt_1()
            .p_2()
            .gap_1()
            .rounded(px(8.))
            .bg(theme.danger.opacity(0.08))
            .child(div().text_sm().font_weight(FontWeight::BOLD).text_color(theme.foreground).child(title))
            .child(div().text_xs().text_color(theme.muted_foreground).child(tf(LANG, "git.merge.progress", &[("done", &done.to_string()), ("total", &total.to_string())])))
            .child(div().h(px(4.)).w_full().rounded_full().bg(theme.border).child(div().h_full().rounded_full().bg(theme.green).w(relative(pct))))
            .children(m.conflicts.iter().enumerate().map(|(i, f)| {
                let path = f.clone();
                h_flex()
                    .id(("git-conflict", i))
                    .px_1()
                    .py(px(2.))
                    .gap_2()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.list_hover))
                    .child(div().w(px(12.)).text_color(theme.danger).font_weight(FontWeight::BOLD).child("!"))
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(12.)).font_family(theme.mono_font_family.clone()).child(f.clone()))
                    .child(div().text_size(px(11.)).text_color(theme.muted_foreground).child(t(LANG, "git.merge.resolve")))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(GitPanelEvent::ResolveConflict { path: path.clone(), kind })))
            }))
            .when(left == 0, |v| v.child(div().text_xs().text_color(theme.green).child(t(LANG, "git.merge.all_done"))))
            .child(
                h_flex()
                    .pt_1()
                    .gap_1()
                    .child(Button::new("git-merge-finish").primary().small().label(t(LANG, "git.merge.finish")).disabled(left > 0 || self.working).on_click(cx.listener(|this, _, window, cx| this.end_merge(true, window, cx))))
                    .child(Button::new("git-merge-abort").ghost().small().text_color(theme.danger).label(t(LANG, "git.merge.abort")).disabled(self.working).on_click(cx.listener(|this, _, window, cx| this.end_merge(false, window, cx)))),
            )
            .child(div().text_size(px(11.)).text_color(theme.muted_foreground).child(t(LANG, "git.merge.abort_hint")))
            .into_any_element()
    }

    /// ↓ Lo que viene: the new commits and files, the clash forecast, how to join and "Traer".
    fn render_incoming(&self, inc: &Incoming, busy: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let n = inc.commits.len();
        let ahead = self.status.ahead;
        let mine: std::collections::HashSet<&str> = self.status.changes.iter().map(|c| c.path.as_str()).collect();
        let clash: Vec<String> = self.predicted.clone().unwrap_or_default();
        let added: u32 = inc.files.iter().map(|f| f.added).sum();
        let removed: u32 = inc.files.iter().map(|f| f.removed).sum();
        let when = self.last_fetch.map(|t| {
            let s = t.elapsed().as_secs();
            if s < 60 { t_now() } else { tf(LANG, "git.when.mins", &[("n", &(s / 60).to_string())]) }
        });
        let strategy = self.strategy;
        let choice = |id: &'static str, st: Strategy, key: &str, hint: &str| {
            let on = strategy == st;
            v_flex()
                .id(id)
                .flex_1()
                .p_1()
                .rounded(px(6.))
                .cursor_pointer()
                .border_1()
                .border_color(if on { theme.yellow } else { theme.border })
                .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(if on { theme.foreground } else { theme.secondary_foreground }).child(t(LANG, key)))
                .child(div().text_size(px(10.5)).text_color(theme.muted_foreground).child(t(LANG, hint)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.strategy = st;
                    cx.notify();
                }))
        };
        v_flex()
            .mx_2()
            .mt_1()
            .p_2()
            .gap_1()
            .rounded(px(8.))
            .bg(theme.cyan.opacity(0.06))
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().text_sm().font_weight(FontWeight::BOLD).text_color(theme.foreground).child(tf(LANG, "git.in.title", &[("up", &inc.upstream)])))
                    .children(when.map(|w| div().text_size(px(10.5)).text_color(theme.muted_foreground).child(w))),
            )
            .child(div().text_xs().text_color(theme.muted_foreground).child(tf(LANG, "git.in.summary", &[("n", &n.to_string()), ("files", &inc.files.len().to_string()), ("added", &added.to_string()), ("removed", &removed.to_string())])))
            .children(inc.commits.iter().take(INCOMING_SHOWN).enumerate().map(|(i, c)| {
                let hash = c.hash.clone();
                h_flex()
                    .id(("git-in-commit", i))
                    .gap_2()
                    .px_1()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.list_hover))
                    .child(div().text_size(px(10.5)).font_family(theme.mono_font_family.clone()).text_color(theme.muted_foreground).child(c.hash.clone()))
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(12.)).text_color(theme.foreground).child(c.subject.clone()))
                    .child(div().text_size(px(10.5)).text_color(theme.muted_foreground).child(c.author.clone()))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(GitPanelEvent::OpenCommit { hash: hash.clone() })))
            }))
            .when(n > INCOMING_SHOWN, |v| v.child(div().px_1().text_size(px(11.)).text_color(theme.muted_foreground).child(tf(LANG, "git.in.more", &[("n", &(n - INCOMING_SHOWN).to_string())]))))
            .child(div().pt_1().text_size(px(10.5)).text_color(theme.muted_foreground).child(t(LANG, "git.in.files")))
            .children(inc.files.iter().take(40).enumerate().map(|(i, f)| {
                let path = f.path.clone();
                let will_clash = clash.iter().any(|c| c == &f.path);
                let touched = mine.contains(f.path.as_str());
                let note = if will_clash {
                    Some((t(LANG, "git.in.will_clash"), theme.danger))
                } else if touched {
                    Some((t(LANG, "git.in.touched"), theme.warning))
                } else {
                    None
                };
                h_flex()
                    .id(("git-in-file", i))
                    .gap_2()
                    .px_1()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.list_hover))
                    .child(div().w(px(12.)).text_size(px(11.)).text_color(match f.status { 'A' => theme.green, 'D' => theme.danger, _ => theme.warning }).child(f.status.to_string()))
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(12.)).font_family(theme.mono_font_family.clone()).child(f.path.clone()))
                    .child(div().text_size(px(10.5)).text_color(theme.muted_foreground).child(format!("+{} −{}", f.added, f.removed)))
                    .children(note.map(|(text, color)| div().text_size(px(10.5)).text_color(color).child(text)))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(GitPanelEvent::OpenIncomingDiff(path.clone()))))
            }))
            .when(ahead > 0, |v| {
                v.child(div().pt_1().text_xs().text_color(theme.warning).child(tf(LANG, "git.in.diverged", &[("ahead", &ahead.to_string()), ("behind", &n.to_string())])))
                    .child(h_flex().gap_1().child(choice("git-st-merge", Strategy::Merge, "git.in.merge", "git.in.merge_hint")).child(choice("git-st-rebase", Strategy::Rebase, "git.in.rebase", "git.in.rebase_hint")))
            })
            .when(!clash.is_empty(), |v| v.child(div().text_xs().text_color(theme.danger).child(tf(LANG, "git.in.clash", &[("files", &clash.join(", "))]))))
            .when(!mine.is_empty(), |v| v.child(div().text_size(px(11.)).text_color(theme.muted_foreground).child(t(LANG, "git.in.stash_note"))))
            .child(
                h_flex()
                    .pt_1()
                    .gap_1()
                    .child(Button::new("git-bring").primary().small().label(tf(LANG, "git.in.bring", &[("n", &n.to_string())])).disabled(busy).on_click(cx.listener(|this, _, window, cx| this.start_remote(Remote::Pull, window, cx)))),
            )
            .into_any_element()
    }

    /// Loads a commit's detail in the background the first time the mouse is over it.
    fn prefetch_detail(&mut self, hash: String, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        if self.details.lock().unwrap().contains_key(&hash) {
            return;
        }
        let details = self.details.clone();
        cx.background_executor()
            .spawn(async move {
                if let Ok(d) = commit_detail(&runner(), &root, &hash) {
                    details.lock().unwrap().insert(hash, d);
                }
            })
            .detach();
    }

    fn cancel_remote(&mut self, cx: &mut Context<Self>) {
        if let Some((_, pid)) = &self.remote {
            if let Some(p) = pid.lock().unwrap().take() {
                kill_tree(p);
            }
        }
        cx.notify();
    }

    fn render_file(&self, ix: usize, f: &FileChange, cx: &mut Context<Self>) -> impl IntoElement {
        let file = f.clone();
        let open = f.clone();
        let sign = if f.staged { "−" } else { "+" };
        let id = (if f.staged { "staged" } else { "change" }, ix);
        h_flex()
            .id(id)
            .w_full()
            .px_2()
            .gap_2()
            .hover(|s| s.bg(cx.theme().list_hover))
            .cursor_pointer()
            .child(div().w(px(14.)).text_color(cx.theme().muted_foreground).child(kind_mark(f)))
            .child(div().flex_1().overflow_hidden().whitespace_nowrap().text_ellipsis().child(f.path.clone()))
            .child(
                Button::new(("toggle", ix + if f.staged { 100_000 } else { 0 }))
                    .ghost()
                    .xsmall()
                    .label(sign)
                    .disabled(self.working)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.toggle_stage(&file, window, cx);
                    })),
            )
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(GitPanelEvent::OpenDiff { path: open.path.clone(), staged: open.staged });
            }))
    }

    fn render_group(&self, staged: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let files: Vec<FileChange> = self.status.changes.iter().filter(|f| f.staged == staged).cloned().collect();
        let title = if staged { t(LANG, "git.staged") } else { t(LANG, "git.changes") };
        let all = if staged { "−" } else { "+" };
        v_flex()
            .child(
                h_flex()
                    .px_2()
                    .pt_2()
                    .gap_2()
                    .child(div().flex_1().text_sm().text_color(cx.theme().muted_foreground).child(format!("{title} ({})", files.len())))
                    .when(!files.is_empty(), |row| {
                        row.child(
                            Button::new(if staged { "unstage-all" } else { "stage-all" })
                                .ghost()
                                .xsmall()
                                .label(all)
                                .disabled(self.working)
                                .on_click(cx.listener(move |this, _, window, cx| this.stage_all(staged, window, cx))),
                        )
                    }),
            )
            .children(files.iter().enumerate().map(|(i, f)| self.render_file(i, f, cx).into_any_element()))
    }

    fn render_identity(&self, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .p_2()
            .gap_1()
            .border_1()
            .border_color(cx.theme().border)
            .rounded_md()
            .child(div().text_sm().child(t(LANG, "git.identity_title")))
            .child(Input::new(&self.name).small())
            .child(Input::new(&self.email).small())
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(t(LANG, "git.identity_note")))
            .child(
                Button::new("identity-save")
                    .primary()
                    .small()
                    .label(t(LANG, "git.identity_save"))
                    .on_click(cx.listener(|this, _, window, cx| this.save_identity(window, cx))),
            )
    }
}

impl Render for GitPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let problem = self.problem.clone().map(|p| match crate::model::branch_search::used_by_worktree(&p) {
            Some(folder) => v_flex()
                .px_2()
                .py_1()
                .gap_1()
                .child(div().text_sm().text_color(cx.theme().warning).child(tf(LANG, "git.in_worktree", &[("path", &folder)])))
                .child(Button::new("git-open-wt").small().primary().label(tf(LANG, "git.open_folder", &[("path", &folder)])).on_click(cx.listener(move |this, _, _, cx| {
                    this.problem = None;
                    cx.emit(GitPanelEvent::OpenFolder(PathBuf::from(folder.clone())));
                }))),
            None => v_flex().px_2().py_1().text_sm().text_color(cx.theme().danger).child(p),
        });
        let identity = self.identity_for.is_some().then(|| self.render_identity(cx));
        let panel = v_flex().id("git-panel").size_full().overflow_y_scroll().gap_1();

        if self.root.is_none() {
            return panel.child(div().p_2().text_color(cx.theme().muted_foreground).child(t(LANG, "git.no_folder")));
        }
        let connect_btn = div().px_2().pt_2().child(match &self.origin {
            // Linked: say so all the time; clicking opens the card with the details.
            Some(url) => Button::new("git-connect")
                .ghost()
                .small()
                .w_full()
                .label(tf(LANG, "git.connect.connected", &[("url", url)]))
                .on_click(cx.listener(|this, _, window, cx| this.open_connect(window, cx))),
            None => Button::new("git-connect")
                .outline()
                .small()
                .w_full()
                .label(t(LANG, "git.connect.open"))
                .on_click(cx.listener(|this, _, window, cx| this.open_connect(window, cx))),
        });
        let panel = if self.show_connect { panel.child(self.connect.clone()) } else { panel.child(connect_btn) };
        match self.is_repo {
            None => return panel.child(div().p_2().text_color(cx.theme().muted_foreground).child(t(LANG, "git.loading"))),
            Some(false) => {
                return panel
                    .p_2()
                    .child(div().child(t(LANG, "git.no_repo")))
                    .child(div().text_sm().text_color(cx.theme().muted_foreground).child(t(LANG, "git.no_repo_hint")))
                    .child(
                        Button::new("git-init")
                            .primary()
                            .small()
                            .label(t(LANG, "git.init"))
                            .disabled(self.working)
                            .on_click(cx.listener(|this, _, window, cx| this.activate(window, cx))),
                    )
                    .children(identity)
                    .children(problem);
            }
            Some(true) => {}
        }

        let st = &self.status;
        let branch = st.branch.clone().unwrap_or_else(|| t(LANG, "git.detached"));
        let sync = format!("↑{} ↓{}", st.ahead, st.behind);
        let merge_box = self.merge.clone().map(|m| self.render_merge(&m, cx));
        let busy_now = self.working || self.remote.is_some();
        let incoming_box = match (&self.merge, &self.incoming) {
            (None, Some(inc)) if !inc.commits.is_empty() => Some(self.render_incoming(&inc.clone(), busy_now, cx)),
            _ => None,
        };
        let st = &self.status;
        let staged_count = st.changes.iter().filter(|f| f.staged).count();
        let has_message = !self.message.read(cx).value().trim().is_empty();
        let busy = self.working || self.remote.is_some();
        let remote_row = match &self.remote {
            Some((kind, _)) => h_flex()
                .gap_2()
                .child(div().flex_1().text_sm().child(t(LANG, if *kind == Remote::Push { "git.pushing" } else { "git.pulling" })))
                .child(
                    Button::new("git-cancel")
                        .danger()
                        .small()
                        .label(t(LANG, "git.cancel"))
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_remote(cx))),
                ),
            None => h_flex()
                .gap_2()
                .child(
                    Button::new("git-pull")
                        .ghost()
                        .small()
                        .label(if st.behind > 0 { tf(LANG, "git.pull_n", &[("n", &st.behind.to_string())]) } else { t(LANG, "git.pull") })
                        .disabled(busy || self.merge.is_some())
                        .on_click(cx.listener(|this, _, window, cx| this.start_remote(Remote::Pull, window, cx))),
                )
                .child(
                    Button::new("git-check")
                        .ghost()
                        .small()
                        .label("⟳")
                        .tooltip(t(LANG, "git.in.check"))
                        .disabled(busy || self.quiet_fetching)
                        .on_click(cx.listener(|this, _, _, cx| this.fetch_quiet(true, cx))),
                )
                .child(
                    Button::new("git-push")
                        .ghost()
                        .small()
                        .label(t(LANG, "git.push"))
                        .disabled(busy || self.merge.is_some())
                        .on_click(cx.listener(|this, _, window, cx| this.start_remote(Remote::Push, window, cx))),
                ),
        };
        let now = now_unix();
        let current = st.branch.clone();
        let branch_menu = Button::new("git-branch")
            .ghost()
            .small()
            .label(format!("⎇ {branch} ▾"))
            .disabled(busy)
            .on_click(cx.listener(|this, _, window, cx| {
                this.branch_picker = !this.branch_picker;
                if this.branch_picker {
                    this.branch_query.update(cx, |i, cx| {
                        i.set_value("", window, cx);
                        i.focus(window, cx);
                    });
                }
                cx.notify();
            }));
        let picker = self.branch_picker.then(|| self.render_branch_picker(current.clone(), cx));
        let new_branch_row = self.show_new_branch.then(|| {
            h_flex()
                .px_2()
                .pt_1()
                .gap_1()
                .child(div().flex_1().child(Input::new(&self.new_branch).small()))
                .child(Button::new("git-branch-create").primary().small().label(t(LANG, "git.create_branch")).on_click(cx.listener(|this, _, window, cx| this.create_new_branch(window, cx))))
                .child(Button::new("git-branch-cancel").ghost().small().label("×").on_click(cx.listener(|this, _, _, cx| {
                    this.show_new_branch = false;
                    cx.notify();
                })))
        });
        panel
            .child(
                h_flex()
                    .px_2()
                    .pt_2()
                    .gap_2()
                    .child(div().flex_1().child(branch_menu))
                    .when(st.branch.as_deref().is_some_and(|b| b != "main" && b != "master"), |h| {
                        match self.pr.clone() {
                            Some(d) => {
                                let pr = d.info.clone();
                                let color = match (pr.state.as_str(), pr.review.as_str()) {
                                    ("OPEN", "APPROVED") | ("MERGED", _) => cx.theme().green,
                                    ("OPEN", "CHANGES_REQUESTED") => cx.theme().red,
                                    _ => cx.theme().yellow,
                                };
                                h.child(Button::new("git-show-pr").ghost().small().text_color(color).label(crate::model::pr_detail::git_label(&pr)).tooltip(pr.label()).on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(GitPanelEvent::ShowPr(pr.number.to_string()));
                                })))
                                .child(Button::new("git-pr-reload").ghost().xsmall().label("↻").on_click(cx.listener(|this, _, _, cx| this.refresh_pr(cx))))
                            }
                            None => h.child(Button::new("git-pr").ghost().small().label(t(LANG, "git.create_pr")).disabled(busy).on_click(cx.listener(|this, _, _, cx| {
                                if let Some(b) = this.status.branch.clone() {
                                    cx.emit(GitPanelEvent::OpenPr(b));
                                }
                            }))),
                        }
                    })
                    .child(div().text_sm().text_color(cx.theme().muted_foreground).child(sync)),
            )
            .children(picker)
            .children(new_branch_row)
            .children(self.render_pr_card(cx))
            .children(merge_box)
            .child(div().px_2().child(remote_row))
            .children(problem)
            .children(incoming_box)
            .child(self.render_group(true, cx))
            .child(self.render_group(false, cx))
            .child(
                v_flex()
                    .px_2()
                    .pt_2()
                    .gap_1()
                    .child(Input::new(&self.message).small())
                    .child(
                        Button::new("git-commit")
                            .primary()
                            .small()
                            .label(t(LANG, "git.commit"))
                            .disabled(busy || staged_count == 0 || !has_message)
                            .on_click(cx.listener(|this, _, window, cx| this.do_commit(window, cx))),
                    ),
            )
            .children(identity)
            .child(div().px_2().pt_3().text_sm().text_color(cx.theme().muted_foreground).child(t(LANG, "git.history")))
            .children(self.history.iter().enumerate().map(|(i, c)| {
                let hover_hash = c.hash.clone();
                let open_hash = c.hash.clone();
                let tip_hash = c.hash.clone();
                let subject = c.subject.clone();
                let details = self.details.clone();
                v_flex()
                    .id(("history", i))
                    .px_2()
                    .py_0p5()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(cx.theme().list_hover))
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            this.prefetch_detail(hover_hash.clone(), cx);
                        }
                    }))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(GitPanelEvent::OpenCommit { hash: open_hash.clone() })))
                    .tooltip(move |window, cx| {
                        let text = match details.lock().unwrap().get(&tip_hash) {
                            Some(d) => format!(
                                "{}\n\n{} · {}\n{}",
                                d.message,
                                d.author,
                                relative_time(&d.when, now_unix()),
                                crate::ui::commit_view::summary(d)
                            ),
                            None => format!("{subject}\n\n{}", t(LANG, "git.commit.click_hint")),
                        };
                        Tooltip::new(text).build(window, cx)
                    })
                    .child(div().text_sm().whitespace_nowrap().overflow_hidden().text_ellipsis().child(c.subject.clone()))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("{} · {} · {}", c.hash, c.author, relative_time(&c.when, now))),
                    )
            }))
    }
}

fn t_now() -> String {
    t(LANG, "git.when.now")
}
