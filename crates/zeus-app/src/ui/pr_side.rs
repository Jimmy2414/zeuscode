//! 🔀 A pull request next to the code (Git → "PR #…", or a PR in Linear): description, review,
//! checks, files (a click opens the file in the editor) and comments. The divider between the code
//! and this panel drags.
use std::path::PathBuf;
use std::process::Command;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Sizable};
use gpui_kit::*;
use gpui_kit::prelude::FluentBuilder as _;
use zeus_core::{t, Lang};

use crate::model::linear::readable_description;
use crate::model::pr_detail::{parse_pr_detail, Check, PrDetail, DETAIL_FIELDS};

const LANG: Lang = Lang::Es;

pub enum PrSideEvent {
    OpenFile(PathBuf),
    Close,
}

impl EventEmitter<PrSideEvent> for PrSide {}

pub struct PrSide {
    root: PathBuf,
    /// What `gh pr view` gets: a number, a URL or a branch.
    target: String,
    detail: Option<PrDetail>,
    loading: bool,
    error: Option<String>,
}

impl PrSide {
    pub fn new(root: PathBuf, target: String, cx: &mut Context<Self>) -> Self {
        let mut s = PrSide { root, target, detail: None, loading: false, error: None };
        s.reload(cx);
        s
    }

    pub fn target(&self) -> &str {
        &self.target
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        let (root, target) = (self.root.clone(), self.target.clone());
        cx.spawn(async move |this, cx| {
            let out = cx
                .background_executor()
                .spawn(async move {
                    let mut cmd = Command::new("gh");
                    cmd.args(["pr", "view", &target, "--json", DETAIL_FIELDS]).current_dir(&root);
                    zeus_core::no_console_window(&mut cmd);
                    cmd.output().map(|o| (String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned()))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                match out {
                    Ok((json, err)) => match parse_pr_detail(&json) {
                        Some(d) => {
                            this.detail = Some(d);
                            this.error = None;
                        }
                        None => this.error = Some(if err.trim().is_empty() { t(LANG, "prside.none") } else { err.trim().to_string() }),
                    },
                    Err(e) => this.error = Some(format!("gh: {e}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for PrSide {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let title = self.detail.as_ref().map(|d| format!("🔀 #{} {}", d.info.number, d.title)).unwrap_or_else(|| "🔀 PR".into());
        let url = self.detail.as_ref().map(|d| d.info.url.clone());
        let header = h_flex()
            .px_3()
            .py_2()
            .gap_2()
            .border_b_1()
            .border_color(theme.border)
            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_sm().font_weight(FontWeight::BOLD).text_color(theme.foreground).child(title))
            .child(Button::new("prs-reload").xsmall().ghost().label("↻").on_click(cx.listener(|this, _, _, cx| this.reload(cx))))
            .children(url.map(|u| Button::new("prs-gh").xsmall().ghost().label("↗ GitHub").on_click(move |_, _, cx| cx.open_url(&u))))
            .child(Button::new("prs-close").xsmall().ghost().label("×").on_click(cx.listener(|_, _, _, cx| cx.emit(PrSideEvent::Close))));
        let section = |label: String| div().pt_3().pb_1().text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(theme.muted_foreground).child(label.to_uppercase());
        let mut body = v_flex().id("prs-body").flex_1().min_h_0().overflow_y_scroll().px_3().pb_3();
        if self.loading && self.detail.is_none() {
            body = body.child(div().pt_2().text_xs().text_color(theme.muted_foreground).child(t(LANG, "prside.loading")));
        }
        if let Some(e) = &self.error {
            body = body.child(div().pt_2().text_xs().text_color(theme.red).child(e.clone()));
        }
        if let Some(d) = &self.detail {
            let review_color = match d.info.review.as_str() {
                "APPROVED" => theme.green,
                "CHANGES_REQUESTED" => theme.red,
                _ => theme.yellow,
            };
            body = body
                .child(div().pt_2().text_size(px(12.)).text_color(review_color).child(d.info.label()))
                .child(div().text_size(px(11.)).text_color(theme.muted_foreground).child(format!("👤 {}", d.author)));
            if !d.checks.is_empty() {
                body = body.child(section(format!("{} · {}", t(LANG, "prside.checks"), d.checks_summary()))).children(d.checks.iter().map(|(name, c)| {
                    let (icon, color) = match c {
                        Check::Ok => ("✓", theme.green),
                        Check::Failed => ("✗", theme.red),
                        Check::Running => ("⏳", theme.yellow),
                    };
                    h_flex().gap_2().text_size(px(12.)).child(div().text_color(color).child(icon)).child(div().text_color(theme.foreground).child(name.clone()))
                }));
            }
            if !d.reviews.is_empty() {
                body = body.child(section(t(LANG, "prside.reviews"))).children(d.reviews.iter().map(|(who, state, text)| {
                    v_flex()
                        .pb_1()
                        .child(div().text_size(px(12.)).text_color(theme.foreground).child(format!("{who} · {state}")))
                        .when(!text.trim().is_empty(), |v| v.child(div().text_size(px(11.5)).text_color(theme.secondary_foreground).child(readable_description(text))))
                }));
            }
            body = body.child(section(format!("{} · {}", t(LANG, "prside.files"), d.files.len()))).children(d.files.iter().enumerate().map(|(i, (path, add, del))| {
                let full = self.root.join(path);
                h_flex()
                    .id(("prs-file", i))
                    .gap_2()
                    .py(px(1.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.list_hover))
                    .text_size(px(12.))
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().font_family(theme.mono_font_family.clone()).text_color(theme.foreground).child(path.clone()))
                    .child(div().text_color(theme.green).child(format!("+{add}")))
                    .child(div().text_color(theme.red).child(format!("−{del}")))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(PrSideEvent::OpenFile(full.clone()))))
            }));
            if !d.body.trim().is_empty() {
                body = body.child(section(t(LANG, "prside.description"))).child(div().text_size(px(12.)).text_color(theme.secondary_foreground).child(readable_description(&d.body)));
            }
            if !d.comments.is_empty() {
                body = body.child(section(format!("{} · {}", t(LANG, "prside.comments"), d.comments.len()))).children(d.comments.iter().map(|(who, text)| {
                    v_flex()
                        .pb_2()
                        .child(div().text_size(px(11.5)).font_weight(FontWeight::BOLD).text_color(theme.foreground).child(who.clone()))
                        .child(div().text_size(px(11.5)).text_color(theme.secondary_foreground).child(readable_description(text).chars().take(1200).collect::<String>()))
                }));
            }
        }
        v_flex().size_full().bg(theme.background).border_l_1().border_color(theme.border).child(header).child(body)
    }
}
