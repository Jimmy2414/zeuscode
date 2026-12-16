//! 📋 Planes: the project's superpowers plans as a live checklist. "▶ Chat" on a task opens a new
//! chat with that task's request written in the box (Juan reviews it and presses Enter).

use super::*;
use crate::model::plans::{load_plans, Plan};

impl Workspace {
    /// Reads the plans again (off the UI thread).
    pub(super) fn refresh_plans(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            self.plans.clear();
            return;
        };
        cx.spawn(async move |this, cx| {
            let plans = cx.background_executor().spawn(async move { load_plans(&root) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.open_plans.is_empty() {
                    if let Some(first) = plans.first() {
                        this.open_plans.insert(first.path.clone());
                    }
                }
                this.plans = plans;
                cx.notify();
            });
        })
        .detach();
    }

    fn chat_for_task(&mut self, plan: &Plan, task: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = plan.tasks.get(task) else { return };
        let rel = self.root.as_ref().and_then(|r| plan.path.strip_prefix(r).ok()).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_else(|| plan.path.to_string_lossy().into_owned());
        let ask = tf(LANG, "plans.ask", &[("task", &t.title), ("plan", &rel)]);
        self.new_chat(window, cx);
        self.assistant.update(cx, |p, cx| p.set_input_text(&ask, window, cx));
    }

    pub(super) fn render_plans(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        if self.plans.is_empty() {
            return div().px_3().py_2().text_xs().text_color(theme.muted_foreground).child(t(LANG, "plans.none")).into_any_element();
        }
        let cards = self.plans.iter().enumerate().map(|(pi, plan)| {
            let (done, total) = plan.progress();
            let pct = if total == 0 { 0. } else { done as f32 / total as f32 };
            let open = self.open_plans.contains(&plan.path);
            let path = plan.path.clone();
            let next = plan.next_task();
            let tasks = open.then(|| {
                v_flex().pl_2().pt_1().gap(px(2.)).children(plan.tasks.iter().enumerate().map(|(ti, task)| {
                    let p = plan.clone();
                    h_flex()
                        .gap_2()
                        .py(px(2.))
                        .text_size(px(12.))
                        .child(div().flex_none().text_color(if task.done() { theme.green } else { theme.muted_foreground }).child(if task.done() { "☑" } else { "◻" }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_color(if Some(ti) == next { theme.foreground } else { theme.secondary_foreground })
                                .child(task.title.clone()),
                        )
                        .when(!task.done(), |r| {
                            r.child(Button::new(("plan-chat", pi * 1000 + ti)).xsmall().ghost().label(t(LANG, "plans.chat")).on_click(cx.listener(move |this, _, window, cx| this.chat_for_task(&p, ti, window, cx))))
                        })
                }))
            });
            v_flex()
                .mx_1()
                .px_2()
                .py(px(6.))
                .rounded(px(6.))
                .child(
                    h_flex()
                        .id(("plan", pi))
                        .gap_2()
                        .cursor_pointer()
                        .child(div().flex_none().text_xs().text_color(theme.muted_foreground).child(if open { "▾" } else { "▸" }))
                        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(12.5)).text_color(theme.foreground).child(plan.title.clone()))
                        .child(div().flex_none().text_size(px(11.)).font_family(theme.mono_font_family.clone()).text_color(if done == total && total > 0 { theme.green } else { theme.muted_foreground }).child(format!("{done}/{total}")))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.open_plans.remove(&path) {
                                this.open_plans.insert(path.clone());
                            }
                            cx.notify();
                        })),
                )
                .child(div().mt_1().h(px(3.)).w_full().rounded_full().bg(theme.secondary).child(div().h_full().w(relative(pct)).rounded_full().bg(if pct >= 1. { theme.green } else { theme.yellow })))
                .children(tasks)
        });
        v_flex().id("plans").size_full().overflow_y_scroll().py_1().gap_1().children(cards).into_any_element()
    }
}
