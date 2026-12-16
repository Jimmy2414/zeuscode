//! 🎫 Linear: my open issues; "Empezar" creates the issue's branch and moves it to In progress.
//! The token is pasted once and kept in the Windows Credential Manager.

use super::*;
use crate::model::linear::{call, issues_query, parse_issues, start_mutation, Issue, TOKEN_NAME};

#[derive(Clone, Debug, Default)]
pub(crate) struct LinearView {
    pub issues: Vec<Issue>,
    pub has_token: bool,
    pub loading: bool,
    pub error: Option<String>,
}

impl Workspace {
    pub(super) fn refresh_linear(&mut self, cx: &mut Context<Self>) {
        self.linear.loading = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let Some(token) = zeus_core::secret_store::load(TOKEN_NAME) else { return (false, Ok(Vec::new())) };
                    (true, call(&token, &issues_query()).and_then(|j| parse_issues(&j)))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (has, r) = result;
                this.linear.has_token = has;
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

    /// Empezar: `git switch -c <rama de Linear>` and the issue to "In progress".
    fn start_issue(&mut self, issue: Issue, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    zeus_git::create_branch(&SystemRunner::default(), &root, &issue.branch).map_err(|e| e.message(LANG))?;
                    if let (Some(state), Some(token)) = (issue.started_state.as_deref(), zeus_core::secret_store::load(TOKEN_NAME)) {
                        if !issue.started {
                            call(&token, &start_mutation(&issue.id, state))?;
                        }
                    }
                    Ok::<String, String>(issue.branch.clone())
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(branch) => {
                        window.push_notification(tf(LANG, "linear.started", &[("branch", &branch)]), cx);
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
        let rows = self.linear.issues.iter().enumerate().map(|(i, is)| {
            let (go, url) = (is.clone(), is.url.clone());
            v_flex()
                .px_3()
                .py(px(5.))
                .gap(px(2.))
                .child(
                    h_flex()
                        .gap_2()
                        .child(div().flex_none().text_size(px(11.)).font_family(theme.mono_font_family.clone()).text_color(theme.cyan).child(is.identifier.clone()))
                        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(12.5)).text_color(theme.foreground).child(is.title.clone())),
                )
                .child(
                    h_flex()
                        .gap_1()
                        .child(div().flex_1().text_size(px(11.)).text_color(if is.started { theme.yellow } else { theme.muted_foreground }).child(is.state.clone()))
                        .child(Button::new(("lin-go", i)).xsmall().ghost().label(t(LANG, "linear.start")).on_click(cx.listener(move |this, _, window, cx| this.start_issue(go.clone(), window, cx))))
                        .child(Button::new(("lin-open", i)).xsmall().ghost().label("↗").on_click(move |_, _, cx| cx.open_url(&url))),
                )
        });
        v_flex()
            .id("linear")
            .size_full()
            .overflow_y_scroll()
            .pb_2()
            .when(self.linear.loading, |d| d.child(div().px_3().py_1().text_xs().text_color(theme.muted_foreground).child(t(LANG, "linear.loading"))))
            .children(self.linear.error.clone().map(|e| div().px_3().py_1().text_xs().text_color(theme.red).child(e)))
            .when(!self.linear.loading && self.linear.issues.is_empty() && self.linear.error.is_none(), |d| d.child(div().px_3().py_1().text_xs().text_color(theme.muted_foreground).child(t(LANG, "linear.none"))))
            .children(rows)
            .child(h_flex().px_3().pt_2().child(Button::new("lin-forget").xsmall().ghost().label(t(LANG, "linear.forget")).on_click(cx.listener(|this, _, _, cx| this.forget_linear_token(cx)))))
            .into_any_element()
    }
}
