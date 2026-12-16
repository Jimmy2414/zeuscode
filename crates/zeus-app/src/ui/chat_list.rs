//! The "💬 Chats" list of the left panel: one row per chat of the project, with a state dot.
//! The workspace owns the chats; this file only draws them and calls back into it.
use std::time::Duration;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Sizable, Theme};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use zeus_core::{t, Lang};

use crate::model::chat::ChatDot;
use crate::model::chats::AgentKind;
use crate::ui::workspace::Workspace;

const LANG: Lang = Lang::Es;

#[derive(Clone, Debug)]
pub struct ChatRow {
    pub id: String,
    pub title: String,
    pub dot: ChatDot,
    pub agent: AgentKind,
    /// The branch of the Claude Code copy the chat works in.
    pub copy: Option<String>,
    pub active: bool,
}

fn agent_name(agent: AgentKind) -> &'static str {
    match agent {
        AgentKind::Claude => "Claude",
        AgentKind::Codex => "Codex",
    }
}

/// The small text on the right of a row: the agent, or what the chat needs.
pub fn dot_label(dot: ChatDot, agent: AgentKind) -> String {
    match dot {
        ChatDot::Idle | ChatDot::Busy => agent_name(agent).to_string(),
        ChatDot::NeedsYou => t(LANG, "chats.needs_you"),
        ChatDot::Done => t(LANG, "chats.done"),
        ChatDot::Error => t(LANG, "chats.cut"),
    }
}

/// Like [`dot_label`], but a chat in a copy shows `🌳 <rama>` while it is quiet or thinking.
pub fn row_label(dot: ChatDot, agent: AgentKind, copy: Option<&str>) -> String {
    match (dot, copy) {
        (ChatDot::Idle | ChatDot::Busy, Some(branch)) => format!("🌳 {branch}"),
        _ => dot_label(dot, agent),
    }
}

/// Gray quiet, yellow thinking, orange waiting for you, green finished, red stopped.
pub fn dot_color(dot: ChatDot, theme: &Theme) -> Hsla {
    match dot {
        ChatDot::Idle => theme.muted_foreground,
        ChatDot::Busy => theme.yellow,
        ChatDot::NeedsYou => theme.warning,
        ChatDot::Done => theme.green,
        ChatDot::Error => theme.red,
    }
}

fn dot_el(i: usize, dot: ChatDot, theme: &Theme) -> AnyElement {
    let d = div().flex_none().size(px(7.)).rounded_full().bg(dot_color(dot, theme));
    if dot == ChatDot::Busy {
        d.with_animation(
            ("chat-dot", i),
            Animation::new(Duration::from_millis(1200)).repeat().with_easing(pulsating_between(0.3, 1.)),
            |d, delta| d.opacity(delta),
        )
        .into_any_element()
    } else {
        d.into_any_element()
    }
}

/// The rows; `renaming` is the chat being renamed and its text box.
pub fn render_chat_list(rows: &[ChatRow], renaming: Option<(&str, &Entity<InputState>)>, cx: &mut Context<Workspace>) -> AnyElement {
    let theme = cx.theme().clone();
    if rows.is_empty() {
        return div().px_3().py_2().text_xs().text_color(theme.muted_foreground).child(t(LANG, "chats.empty")).into_any_element();
    }
    let view = cx.entity();
    let list = rows.iter().enumerate().map(|(i, r)| {
        let editing = renaming.filter(|(id, _)| *id == r.id).map(|(_, input)| input.clone());
        let title: AnyElement = match editing {
            Some(input) => div().flex_1().min_w_0().child(Input::new(&input).xsmall()).into_any_element(),
            None => div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(12.5))
                .text_color(if r.active { theme.foreground } else { theme.secondary_foreground })
                .child(if r.title.is_empty() { t(LANG, "chats.untitled") } else { r.title.clone() })
                .into_any_element(),
        };
        let (open_id, menu_id) = (r.id.clone(), r.id.clone());
        let menu_view = view.clone();
        h_flex()
            .id(("chat-row", i))
            .mx_1()
            .px_2()
            .py(px(5.))
            .gap_2()
            .rounded(px(6.))
            .cursor_pointer()
            .border_l_2()
            .border_color(if r.active { theme.yellow } else { transparent_black() })
            .when(r.active, |h| h.bg(theme.list_active))
            .hover(|s| s.bg(theme.secondary))
            .child(dot_el(i, r.dot, &theme))
            .child(title)
            .child(div().flex_none().text_size(px(11.)).text_color(if r.dot == ChatDot::NeedsYou { theme.warning } else { theme.muted_foreground }).child(row_label(r.dot, r.agent, r.copy.as_deref())))
            .on_click(cx.listener(move |this, _, window, cx| this.open_chat(&open_id, window, cx)))
            .context_menu(move |menu, _, _| {
                let (v1, v2) = (menu_view.clone(), menu_view.clone());
                let (a, b) = (menu_id.clone(), menu_id.clone());
                menu.item(PopupMenuItem::new(t(LANG, "chats.rename")).on_click(move |_, window, cx| {
                    v1.update(cx, |this, cx| this.start_rename(&a, window, cx));
                }))
                .item(PopupMenuItem::new(t(LANG, "chats.delete")).on_click(move |_, window, cx| {
                    v2.update(cx, |this, cx| this.ask_delete_chat(&b, window, cx));
                }))
            })
    });
    v_flex().id("chat-list").size_full().overflow_y_scroll().py_1().gap(px(1.)).children(list).into_any_element()
}
