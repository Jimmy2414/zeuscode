//! "Qué cambió en este commit": full message, files with +/−, and each file's diff, in the center.

use std::path::PathBuf;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Sizable, WindowExt as _};
use gpui_kit::*;
use zeus_core::{t, tf, Lang, SystemRunner};
use zeus_git::{commit_file_diff, CommitDetail, CommitFile};

use crate::ui::diff_view::{CloseDiff, DiffView};

const LANG: Lang = Lang::Es;

pub struct CloseCommit;

impl EventEmitter<CloseCommit> for CommitView {}

pub struct CommitView {
    root: PathBuf,
    detail: CommitDetail,
    /// The file whose diff is open, if any.
    file: Option<Entity<DiffView>>,
    _subs: Vec<Subscription>,
}

/// "3 archivos · +40 −12", for the header and the history tooltip.
pub fn summary(d: &CommitDetail) -> String {
    let added: u32 = d.files.iter().map(|f| f.added).sum();
    let removed: u32 = d.files.iter().map(|f| f.removed).sum();
    tf(LANG, "git.commit.summary", &[("n", &d.files.len().to_string()), ("added", &added.to_string()), ("removed", &removed.to_string())])
}

fn status_label(f: &CommitFile) -> String {
    let key = match f.status {
        'A' => "git.commit.added",
        'D' => "git.commit.deleted",
        'R' => "git.commit.renamed",
        _ => "git.commit.modified",
    };
    t(LANG, key)
}

impl CommitView {
    pub fn new(root: PathBuf, detail: CommitDetail) -> Self {
        CommitView { root, detail, file: None, _subs: Vec::new() }
    }

    fn open_file(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.root.clone();
        let hash = self.detail.hash.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Some(file) = this.update(cx, |this, _| this.detail.files.iter().find(|f| f.path == path).cloned()).ok().flatten() else { return };
            let lines = cx.background_executor().spawn(async move { commit_file_diff(&SystemRunner::default(), &root, &hash, &file) }).await;
            let _ = this.update_in(cx, |this, window, cx| match lines {
                Ok(lines) => {
                    let view = cx.new(|_| DiffView::new(path, lines));
                    this._subs.push(cx.subscribe_in(&view, window, |this, _, _: &CloseDiff, _, cx| {
                        this.file = None;
                        cx.notify();
                    }));
                    this.file = Some(view);
                    cx.notify();
                }
                Err(e) => window.push_notification(e.message(LANG), cx),
            });
        })
        .detach();
    }
}

impl Render for CommitView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(f) = &self.file {
            return v_flex().size_full().child(f.clone());
        }
        let th = cx.theme();
        let d = &self.detail;
        let when = crate::ui::git_panel::relative_time(&d.when, crate::ui::git_panel::now_unix());
        let header = h_flex()
            .px_2()
            .py_1()
            .gap_2()
            .border_b_1()
            .border_color(th.border)
            .child(div().flex_1().child(tf(LANG, "git.commit.title", &[("hash", &d.hash)])))
            .child(
                Button::new("commit-back")
                    .ghost()
                    .small()
                    .label(t(LANG, "git.back_to_editor"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(CloseCommit))),
            );
        let message = v_flex()
            .m_2()
            .p_2()
            .gap_1()
            .rounded_md()
            .bg(th.secondary)
            .child(div().text_xs().text_color(th.muted_foreground).child(format!("{} · {} · {}", d.author, when, summary(d))))
            .child(div().whitespace_normal().child(d.message.clone()));
        let muted = th.muted_foreground;
        let green = th.green;
        let red = th.red;
        let hover = th.list_hover;
        let files = self.detail.files.clone();
        let list = v_flex().px_2().children(files.into_iter().enumerate().map(|(i, f)| {
            let path = f.path.clone();
            h_flex()
                .id(("commit-file", i))
                .w_full()
                .px_2()
                .py_0p5()
                .gap_2()
                .rounded_md()
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(div().w(px(90.)).text_xs().text_color(muted).child(status_label(&f)))
                .child(div().flex_1().overflow_hidden().whitespace_nowrap().text_ellipsis().child(f.path.clone()))
                .child(div().text_xs().text_color(green).child(format!("+{}", f.added)))
                .child(div().text_xs().text_color(red).child(format!("−{}", f.removed)))
                .on_click(cx.listener(move |this, _, window, cx| this.open_file(path.clone(), window, cx)))
        }));
        v_flex()
            .size_full()
            .child(header)
            .child(
                div()
                    .id("commit-body")
                    .flex_1()
                    .overflow_y_scroll()
                    .child(message)
                    .child(div().px_2().pt_2().text_sm().text_color(muted).child(t(LANG, "git.commit.files")))
                    .child(list),
            )
    }
}
