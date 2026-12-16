//! 🎫 Linear: my open issues of the project's team / project (⚙ Filtros). A card unfolds with the
//! description, its pull requests (and their review state) and the branches that already carry its
//! key; "Ir a esta rama" switches to one, "Crear rama…" asks the name and the base first.

use std::collections::HashMap;

use super::*;
use crate::model::linear::{branches_for_issue, call, is_review_state, issues_query_for, parse_issues, parse_pr_list, parse_pr_status, parse_teams, priority_label, prs_for_issue, readable_description, start_mutation, teams_query, Issue, PrInfo, Team, PR_FIELDS, TOKEN_NAME};
use crate::model::project_config::ProjectConfig;

#[derive(Clone, Debug, Default)]
pub(crate) struct IssueDetail {
    pub branches: Vec<String>,
    /// (url, "PR #1734 → develop · abierto · aprobado")
    pub prs: Vec<(String, String)>,
    pub loaded: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct StartDraft {
    pub issue: Issue,
    pub base: Option<String>,
    pub bases: Vec<String>,
    pub move_state: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct LinearView {
    pub issues: Vec<Issue>,
    pub has_token: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub expanded: Option<String>,
    pub details: HashMap<String, IssueDetail>,
    pub start: Option<StartDraft>,
    pub settings_open: bool,
    pub teams: Vec<Team>,
    pub config: ProjectConfig,
    /// The repo's PRs (one `gh pr list` per refresh), matched to issues by key.
    pub prs: Vec<PrInfo>,
}

impl Workspace {
    pub(super) fn refresh_linear(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        self.linear.loading = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let config = ProjectConfig::load(&settings_dir(), &root);
                    let Some(token) = zeus_core::secret_store::load(TOKEN_NAME) else { return (false, config, Ok(Vec::new()), Vec::new()) };
                    let q = issues_query_for(config.linear_team.as_deref(), config.linear_project.as_deref(), config.linear_everyone);
                    let hide_review = config.linear_hide_review;
                    let issues = call(&token, &q).and_then(|j| parse_issues(&j)).map(|v| v.into_iter().filter(|i| !hide_review || !is_review_state(&i.state)).collect());
                    let mut cmd = Command::new("gh");
                    cmd.args(["pr", "list", "--state", "all", "--limit", "300", "--json", PR_FIELDS]).current_dir(&root);
                    no_console_window(&mut cmd);
                    let prs = cmd.output().ok().map(|o| parse_pr_list(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default();
                    (true, config, issues, prs)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (has, config, r, prs) = result;
                this.linear.has_token = has;
                this.linear.prs = prs;
                this.linear.config = config;
                this.linear.loading = false;
                match r {
                    Ok(v) => {
                        this.linear.issues = v;
                        this.linear.error = None;
                    }
                    Err(e) => this.linear.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_linear_token(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let token = self.linear_token.read(cx).value().trim().to_string();
        if token.is_empty() {
            return;
        }
        match zeus_core::secret_store::save(TOKEN_NAME, &token) {
            Ok(()) => {
                self.linear_token.update(cx, |i, cx| i.set_value("", window, cx));
                self.refresh_linear(cx);
            }
            Err(e) => self.linear.error = Some(e.to_string()),
        }
        cx.notify();
    }

    fn forget_linear_token(&mut self, cx: &mut Context<Self>) {
        zeus_core::secret_store::delete(TOKEN_NAME);
        self.linear = LinearView::default();
        cx.notify();
    }

    /// Unfolds a card and reads its branches (local + remote) and its PRs' state (gh).
    fn toggle_issue(&mut self, issue: &Issue, cx: &mut Context<Self>) {
        if self.linear.expanded.as_deref() == Some(issue.id.as_str()) {
            self.linear.expanded = None;
            cx.notify();
            return;
        }
        self.linear.expanded = Some(issue.id.clone());
        self.linear.start = None;
        cx.notify();
        let Some(root) = self.root.clone() else { return };
        let known: Vec<String> = self.linear.prs.iter().map(|p| p.url.clone()).collect();
        let (id, key) = (issue.id.clone(), issue.identifier.clone());
        let prs: Vec<String> = issue.prs.iter().filter(|u| !known.contains(u)).cloned().collect();
        cx.spawn(async move |this, cx| {
            let detail = cx
                .background_executor()
                .spawn(async move {
                    let run = SystemRunner::default();
                    let local = zeus_git::branches(&run, &root).map(|b| b.local).unwrap_or_default();
                    let remote = zeus_git::remote_branches(&run, &root).unwrap_or_default();
                    let branches = branches_for_issue(&key, &local, &remote);
                    let prs = prs
                        .into_iter()
                        .map(|url| {
                            let mut cmd = Command::new("gh");
                            cmd.args(["pr", "view", &url, "--json", "number,state,isDraft,reviewDecision,baseRefName,headRefName"]).current_dir(&root);
                            no_console_window(&mut cmd);
                            let status = cmd.output().ok().and_then(|o| parse_pr_status(&String::from_utf8_lossy(&o.stdout))).unwrap_or_else(|| url.rsplit('/').next().map(|n| format!("PR #{n}")).unwrap_or_default());
                            (url, status)
                        })
                        .collect();
                    IssueDetail { branches, prs, loaded: true }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.linear.details.insert(id, detail);
                cx.notify();
            });
        })
        .detach();
    }

    fn go_to_branch(&mut self, branch: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let b = branch.clone();
            let r = cx.background_executor().spawn(async move { zeus_git::switch_branch(&SystemRunner::default(), &root, &b).map_err(|e| e.message(LANG)) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                match r {
                    Ok(()) => {
                        window.push_notification(tf(LANG, "linear.switched", &[("branch", &branch)]), cx);
                        this.git.update(cx, |g, cx| g.refresh(cx));
                        this.reload_from_disk(window, cx);
                    }
                    Err(e) => window.push_notification(tf(LANG, "linear.failed", &[("msg", &e)]), cx),
                }
            });
        })
        .detach();
    }

    /// "Crear rama…": the draft with the branch name and the base to choose (develop suggested).
    fn open_start(&mut self, issue: Issue, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        cx.spawn(async move |this, cx| {
            let (bases, current) = cx
                .background_executor()
                .spawn(async move {
                    let run = SystemRunner::default();
                    let b = zeus_git::branches(&run, &root).unwrap_or_default();
                    let mut all = b.local.clone();
                    for r in zeus_git::remote_branches(&run, &root).unwrap_or_default() {
                        if !all.contains(&r) {
                            all.push(r);
                        }
                    }
                    (all, b.current.unwrap_or_default())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let base = crate::model::pr::suggested_base(&bases, &current).or_else(|| bases.iter().find(|b| b.ends_with("/develop") || b.ends_with("/main")).cloned());
                this.linear.start = Some(StartDraft { move_state: !issue.started, issue, base, bases });
                cx.notify();
            });
        })
        .detach();
    }

    fn confirm_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(root), Some(draft)) = (self.root.clone(), self.linear.start.clone()) else { return };
        let Some(base) = draft.base.clone() else { return };
        let name = self.linear_branch.read(cx).value().trim().to_string();
        let name = if name.is_empty() { draft.issue.branch.clone() } else { name };
        self.linear.start = None;
        cx.spawn_in(window, async move |this, cx| {
            let n = name.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    zeus_git::create_branch_from(&SystemRunner::default(), &root, &n, &base).map_err(|e| e.message(LANG))?;
                    if draft.move_state {
                        if let (Some(state), Some(token)) = (draft.issue.started_state.as_deref(), zeus_core::secret_store::load(TOKEN_NAME)) {
                            call(&token, &start_mutation(&draft.issue.id, state))?;
                        }
                    }
                    Ok::<(), String>(())
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(()) => {
                        window.push_notification(tf(LANG, "linear.started", &[("branch", &name)]), cx);
                        this.git.update(cx, |g, cx| g.refresh(cx));
                        this.reload_from_disk(window, cx);
                        this.refresh_linear(cx);
                    }
                    Err(e) => window.push_notification(tf(LANG, "linear.failed", &[("msg", &e)]), cx),
                }
            });
        })
        .detach();
    }

    fn open_linear_settings(&mut self, cx: &mut Context<Self>) {
        self.linear.settings_open = !self.linear.settings_open;
        cx.notify();
        if !self.linear.settings_open || !self.linear.teams.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let teams = cx
                .background_executor()
                .spawn(async move { zeus_core::secret_store::load(TOKEN_NAME).map(|t| call(&t, &teams_query()).and_then(|j| parse_teams(&j))).unwrap_or_else(|| Ok(Vec::new())) })
                .await;
            let _ = this.update(cx, |this, cx| {
                match teams {
                    Ok(t) => this.linear.teams = t,
                    Err(e) => this.linear.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn set_linear_filter(&mut self, team: Option<String>, project: Option<String>, show_review: bool, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        let mut c = self.linear.config.clone();
        c.linear_team = team;
        c.linear_project = project;
        c.linear_hide_review = !show_review;
        let _ = c.save(&settings_dir(), &root);
        self.linear.config = c;
        self.refresh_linear(cx);
    }

    fn render_linear_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let cfg = self.linear.config.clone();
        let view = cx.entity();
        let team_name = cfg.linear_team.as_ref().and_then(|t| self.linear.teams.iter().find(|x| &x.id == t)).map(|t| format!("{} · {}", t.key, t.name)).unwrap_or_else(|| t(LANG, "linear.all_teams"));
        let projects: Vec<(String, String)> = cfg.linear_team.as_ref().and_then(|t| self.linear.teams.iter().find(|x| &x.id == t)).map(|t| t.projects.clone()).unwrap_or_default();
        let project_name = cfg.linear_project.as_ref().and_then(|p| projects.iter().find(|x| &x.0 == p)).map(|p| p.1.clone()).unwrap_or_else(|| t(LANG, "linear.all_projects"));
        let teams = self.linear.teams.clone();
        let (v1, v2) = (view.clone(), view.clone());
        let show_review = !cfg.linear_hide_review;
        let everyone = cfg.linear_everyone;
        let team_menu = Button::new("lin-team").small().ghost().label(format!("{team_name} ▾")).dropdown_menu(move |menu, _, _| {
            let mut menu = menu.item({
                let v = v1.clone();
                PopupMenuItem::new(t(LANG, "linear.all_teams")).on_click(move |_, _, cx| v.update(cx, |this, cx| this.set_linear_filter(None, None, show_review, cx)))
            });
            for tm in teams.iter() {
                let (v, id) = (v1.clone(), tm.id.clone());
                menu = menu.item(PopupMenuItem::new(format!("{} · {}", tm.key, tm.name)).on_click(move |_, _, cx| v.update(cx, |this, cx| this.set_linear_filter(Some(id.clone()), None, show_review, cx))));
            }
            menu
        });
        let team_id = cfg.linear_team.clone();
        let project_menu = Button::new("lin-project").small().ghost().label(format!("{project_name} ▾")).disabled(team_id.is_none()).dropdown_menu(move |menu, _, _| {
            let mut menu = menu.item({
                let (v, t2) = (v2.clone(), team_id.clone());
                PopupMenuItem::new(t(LANG, "linear.all_projects")).on_click(move |_, _, cx| v.update(cx, |this, cx| this.set_linear_filter(t2.clone(), None, show_review, cx)))
            });
            for (id, name) in projects.iter() {
                let (v, t2, p) = (v2.clone(), team_id.clone(), id.clone());
                menu = menu.item(PopupMenuItem::new(name.clone()).on_click(move |_, _, cx| v.update(cx, |this, cx| this.set_linear_filter(t2.clone(), Some(p.clone()), show_review, cx))));
            }
            menu
        });
        let (t3, p3) = (cfg.linear_team.clone(), cfg.linear_project.clone());
        v_flex()
            .mx_2()
            .my_1()
            .p_2()
            .gap_1()
            .rounded(px(8.))
            .border_1()
            .border_color(theme.border)
            .child(div().text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(theme.muted_foreground).child(t(LANG, "linear.filters").to_uppercase()))
            .child(h_flex().gap_1().child(div().w(px(64.)).text_xs().text_color(theme.muted_foreground).child(t(LANG, "linear.team"))).child(team_menu))
            .child(h_flex().gap_1().child(div().w(px(64.)).text_xs().text_color(theme.muted_foreground).child(t(LANG, "linear.project"))).child(project_menu))
            .child(
                Button::new("lin-review")
                    .xsmall()
                    .ghost()
                    .label(format!("{} {}", if show_review { "☑" } else { "☐" }, t(LANG, "linear.show_review")))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_linear_filter(t3.clone(), p3.clone(), !show_review, cx))),
            )
            .child(Button::new("lin-everyone").xsmall().ghost().label(format!("{} {}", if everyone { "☑" } else { "☐" }, t(LANG, "linear.everyone"))).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(root) = this.root.clone() {
                    this.linear.config.linear_everyone = !everyone;
                    let _ = this.linear.config.save(&settings_dir(), &root);
                    this.refresh_linear(cx);
                }
            })))
            .into_any_element()
    }

    fn render_issue(&self, i: usize, is: &Issue, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let open = self.linear.expanded.as_deref() == Some(is.id.as_str());
        let toggle = is.clone();
        let header = h_flex()
            .id(("lin-row", i))
            .gap_2()
            .cursor_pointer()
            .child(div().flex_none().text_xs().text_color(theme.muted_foreground).child(if open { "▾" } else { "▸" }))
            .child(div().flex_none().text_size(px(11.)).font_family(theme.mono_font_family.clone()).text_color(theme.cyan).child(is.identifier.clone()))
            .child(div().flex_1().min_w_0().when(!open, |d| d.overflow_hidden().text_ellipsis().whitespace_nowrap()).text_size(px(12.5)).text_color(theme.foreground).child(is.title.clone()))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_issue(&toggle, cx)));
        let matched = prs_for_issue(&is.identifier, &self.linear.prs);
        let prio = priority_label(is.priority);
        let state = h_flex()
            .pl_4()
            .gap_2()
            .flex_wrap()
            .text_size(px(11.))
            .child(div().text_color(if is.started { theme.yellow } else { theme.muted_foreground }).child(is.state.clone()))
            .when(!prio.is_empty(), |d| d.child(div().text_color(theme.muted_foreground).child(prio)))
            .child(div().text_color(theme.muted_foreground).child(if is.assignee.is_empty() { t(LANG, "linear.unassigned") } else { format!("👤 {}", is.assignee) }))
            .children(matched.first().map(|p| div().text_color(if p.review == "CHANGES_REQUESTED" { theme.red } else { theme.green }).child(p.short())));
        let body = open.then(|| {
            let detail = self.linear.details.get(&is.id).cloned().unwrap_or_default();
            let url = is.url.clone();
            let desc: String = readable_description(&is.description).chars().take(900).collect();
            let list_prs: Vec<PrInfo> = matched.iter().map(|p| (*p).clone()).collect();
            let start_btn = (detail.loaded && detail.branches.is_empty() && list_prs.is_empty() && self.linear.start.is_none()).then(|| {
                let iss = is.clone();
                Button::new(("lin-create", i)).xsmall().primary().label(t(LANG, "linear.create_branch")).on_click(cx.listener(move |this, _, window, cx| {
                    let b = iss.branch.clone();
                    this.linear_branch.update(cx, |inp, cx| inp.set_value(b, window, cx));
                    this.open_start(iss.clone(), cx);
                }))
            });
            v_flex()
                .pl_4()
                .pt_1()
                .gap_1()
                .when(!desc.trim().is_empty(), |d| d.child(div().text_size(px(11.5)).text_color(theme.secondary_foreground).child(desc)))
                .when(!detail.loaded, |d| d.child(div().text_xs().text_color(theme.muted_foreground).child(t(LANG, "linear.checking"))))
                .children(list_prs.iter().enumerate().map(|(k, p)| {
                    let n = p.number.to_string();
                    div().id(("lin-lpr", i * 100 + k)).text_size(px(11.5)).text_color(if p.review == "CHANGES_REQUESTED" { theme.red } else { theme.green }).cursor_pointer().hover(|s| s.underline()).child(format!("🔀 {}", p.label())).on_click(cx.listener(move |this, _, window, cx| this.show_pr(n.clone(), window, cx)))
                }))
                .children(detail.prs.iter().enumerate().map(|(k, (u, status))| {
                    let u = u.clone();
                    div().id(("lin-pr", i * 100 + k)).text_size(px(11.5)).text_color(theme.green).cursor_pointer().hover(|s| s.underline()).child(format!("🔀 {status}")).on_click(cx.listener(move |this, _, window, cx| this.show_pr(u.clone(), window, cx)))
                }))
                .children(detail.branches.iter().enumerate().map(|(k, b)| {
                    let b2 = b.clone();
                    h_flex()
                        .gap_2()
                        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().text_size(px(11.5)).font_family(theme.mono_font_family.clone()).text_color(theme.foreground).child(format!("⎇ {b}")))
                        .child(Button::new(("lin-go", i * 100 + k)).xsmall().ghost().label(t(LANG, "linear.go_branch")).on_click(cx.listener(move |this, _, window, cx| this.go_to_branch(b2.clone(), window, cx))))
                }))
                .when(detail.loaded && detail.branches.is_empty() && list_prs.is_empty(), |d| d.child(div().text_xs().text_color(theme.muted_foreground).child(t(LANG, "linear.no_branch"))))
                .child(h_flex().gap_1().children(start_btn).child(Button::new(("lin-open", i)).xsmall().ghost().label(t(LANG, "linear.open")).on_click(move |_, _, cx| cx.open_url(&url))))
                .children(self.linear.start.as_ref().filter(|s| s.issue.id == is.id).map(|draft| self.render_start(draft, cx)))
        });
        v_flex().px_3().py(px(5.)).gap(px(2.)).border_b_1().border_color(theme.border).child(header).child(state).children(body).into_any_element()
    }

    fn render_start(&self, draft: &StartDraft, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let view = cx.entity();
        let bases = draft.bases.clone();
        let base_label = draft.base.clone().unwrap_or_else(|| t(LANG, "linear.pick_base"));
        let base_menu = Button::new("lin-base").xsmall().ghost().label(format!("{base_label} ▾")).dropdown_menu(move |menu, _, _| {
            let mut menu = menu;
            for b in bases.iter() {
                let (v, name) = (view.clone(), b.clone());
                menu = menu.item(PopupMenuItem::new(b.clone()).on_click(move |_, _, cx| {
                    v.update(cx, |this, cx| {
                        if let Some(d) = this.linear.start.as_mut() {
                            d.base = Some(name.clone());
                        }
                        cx.notify();
                    });
                }));
            }
            menu
        });
        let mv = draft.move_state;
        v_flex()
            .mt_1()
            .p_2()
            .gap_1()
            .rounded(px(8.))
            .border_1()
            .border_color(theme.yellow.opacity(0.4))
            .child(div().text_size(px(11.)).text_color(theme.muted_foreground).child(t(LANG, "linear.branch_name")))
            .child(gpui_kit::component::input::Input::new(&self.linear_branch).xsmall())
            .child(h_flex().gap_1().child(div().text_size(px(11.)).text_color(theme.muted_foreground).child(t(LANG, "linear.from"))).child(base_menu))
            .child(Button::new("lin-move").xsmall().ghost().label(format!("{} {}", if mv { "☑" } else { "☐" }, t(LANG, "linear.move_state"))).on_click(cx.listener(|this, _, _, cx| {
                if let Some(d) = this.linear.start.as_mut() {
                    d.move_state = !d.move_state;
                }
                cx.notify();
            })))
            .child(
                h_flex()
                    .gap_1()
                    .child(Button::new("lin-confirm").xsmall().primary().label(t(LANG, "linear.confirm")).disabled(draft.base.is_none()).on_click(cx.listener(|this, _, window, cx| this.confirm_start(window, cx))))
                    .child(Button::new("lin-cancel").xsmall().ghost().label(t(LANG, "dialog.cancel")).on_click(cx.listener(|this, _, _, cx| {
                        this.linear.start = None;
                        cx.notify();
                    }))),
            )
            .into_any_element()
    }

    pub(super) fn render_linear(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        if !self.linear.has_token && !self.linear.loading {
            return v_flex()
                .px_3()
                .py_2()
                .gap_2()
                .child(div().text_xs().text_color(theme.muted_foreground).child(t(LANG, "linear.need_token")))
                .child(gpui_kit::component::input::Input::new(&self.linear_token).small())
                .child(Button::new("lin-save").small().primary().label(t(LANG, "linear.save")).on_click(cx.listener(|this, _, window, cx| this.save_linear_token(window, cx))))
                .children(self.linear.error.clone().map(|e| div().text_xs().text_color(theme.red).child(e)))
                .into_any_element();
        }
        let issues = self.linear.issues.clone();
        v_flex()
            .id("linear")
            .size_full()
            .overflow_y_scroll()
            .pb_2()
            .child(
                h_flex()
                    .px_2()
                    .pt_1()
                    .gap_1()
                    .child(Button::new("lin-filters").xsmall().ghost().label(t(LANG, "linear.filters_btn")).on_click(cx.listener(|this, _, _, cx| this.open_linear_settings(cx))))
                    .child(Button::new("lin-reload").xsmall().ghost().label("↻").on_click(cx.listener(|this, _, _, cx| this.refresh_linear(cx)))),
            )
            .when(self.linear.settings_open, |d| d.child(self.render_linear_settings(cx)))
            .when(self.linear.loading, |d| d.child(div().px_3().py_1().text_xs().text_color(theme.muted_foreground).child(t(LANG, "linear.loading"))))
            .children(self.linear.error.clone().map(|e| div().px_3().py_1().text_xs().text_color(theme.red).child(e)))
            .when(!self.linear.loading && issues.is_empty() && self.linear.error.is_none(), |d| d.child(div().px_3().py_1().text_xs().text_color(theme.muted_foreground).child(t(LANG, "linear.none"))))
            .children(issues.iter().enumerate().map(|(i, is)| self.render_issue(i, is, cx)))
            .child(h_flex().px_3().pt_2().child(Button::new("lin-forget").xsmall().ghost().label(t(LANG, "linear.forget")).on_click(cx.listener(|this, _, _, cx| this.forget_linear_token(cx)))))
            .into_any_element()
    }
}
