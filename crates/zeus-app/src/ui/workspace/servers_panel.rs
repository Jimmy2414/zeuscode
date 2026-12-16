//! 🔌 Servidores: every local server listening on a port (from any project), with its process,
//! Abrir and Detener. The ones ZeusCode started are marked; stopping another one asks first.

use super::*;
use crate::model::servers::{scan, Server};

/// How often the list is read again (netstat + tasklist, off the UI thread).
const SERVERS_EVERY: Duration = Duration::from_secs(4);

impl Workspace {
    pub(super) fn start_servers_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| loop {
            let Ok(ours) = this.update(cx, |this, _| this.our_pids.clone()) else { break };
            let list = cx.background_executor().spawn(async move { scan(&ours) }).await;
            if this
                .update(cx, |this, cx| {
                    if this.servers != list {
                        this.servers = list;
                        cx.notify();
                    }
                })
                .is_err()
            {
                break;
            }
            cx.background_executor().timer(SERVERS_EVERY).await;
        })
        .detach();
    }

    fn stop_server(&mut self, s: &Server, window: &mut Window, cx: &mut Context<Self>) {
        let pid = s.pid;
        if s.ours {
            std::thread::spawn(move || zeus_core::kill_tree(pid));
            return;
        }
        let what = format!("{} · :{}", s.name, s.port);
        window.open_alert_dialog(cx, move |dialog, _, _| {
            dialog
                .title(t(LANG, "servers.stop_title"))
                .description(tf(LANG, "servers.stop_confirm", &[("what", &what)]))
                .close_button(true)
                .footer(
                    h_flex()
                        .gap_2()
                        .justify_end()
                        .w_full()
                        .child(Button::new("srv-cancel").ghost().label(t(LANG, "dialog.cancel")).on_click(|_, window, cx| window.close_dialog(cx)))
                        .child(Button::new("srv-stop").danger().label(t(LANG, "usage.stop")).on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            std::thread::spawn(move || zeus_core::kill_tree(pid));
                        })),
                )
        });
    }

    pub(super) fn render_servers(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        if self.servers.is_empty() {
            return div().px_3().py_2().text_xs().text_color(theme.muted_foreground).child(t(LANG, "servers.none")).into_any_element();
        }
        let rows = self.servers.iter().enumerate().map(|(i, s)| {
            let (open, stop) = (s.url.clone(), s.clone());
            h_flex()
                .id(("srv", i))
                .mx_1()
                .px_2()
                .py(px(6.))
                .gap_2()
                .rounded(px(6.))
                .hover(|st| st.bg(theme.secondary))
                .child(div().flex_none().size(px(7.)).rounded_full().bg(if s.ours { theme.green } else { theme.cyan }))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_size(px(12.5)).font_family(theme.mono_font_family.clone()).text_color(theme.foreground).child(format!(":{}", s.port)))
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(theme.muted_foreground)
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(if s.ours { format!("{} · ZeusCode", s.name) } else { s.name.clone() }),
                        ),
                )
                .child(Button::new(("srv-open", i)).xsmall().ghost().label(t(LANG, "servers.open")).on_click(move |_, _, cx| cx.open_url(&open)))
                .child(Button::new(("srv-kill", i)).xsmall().ghost().label("■").tooltip(t(LANG, "usage.stop")).on_click(cx.listener(move |this, _, window, cx| this.stop_server(&stop, window, cx))))
        });
        v_flex().id("servers").size_full().overflow_y_scroll().py_1().gap(px(1.)).children(rows).into_any_element()
    }
}
