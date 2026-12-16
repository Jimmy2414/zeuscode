//! 🤖 Tablero: the project's chats in three columns (working, need you, done). A card that waits
//! for a permission is answered right there; a click on a card opens its chat.

use super::*;
use crate::model::chat::{ChatDot, Item};
use crate::ui::assistant_card::accept_option;

#[derive(Clone)]
struct Card {
    id: String,
    title: String,
    dot: ChatDot,
    files: usize,
    copy: Option<String>,
    /// The waiting permission: tool id, what it wants, and the "allow once" option.
    waiting: Option<(String, String, Option<String>)>,
}

impl Workspace {
    pub(super) fn toggle_board(&mut self, cx: &mut Context<Self>) {
        self.board_open = !self.board_open;
        cx.notify();
    }

    fn board_cards(&self, cx: &App) -> Vec<Card> {
        let panel = self.assistant.read(cx);
        self.chats
            .chats
            .iter()
            .map(|c| {
                let chat = panel.chat_by_id(&c.id);
                let waiting = chat.and_then(|ch| {
                    let (tool, title) = ch.waiting_card()?;
                    let options = ch.items.iter().find_map(|i| match i {
                        Item::Permission(p) if p.tool_id == tool => Some(p.options.clone()),
                        _ => None,
                    })?;
                    Some((tool, title, accept_option(&options)))
                });
                Card {
                    id: c.id.clone(),
                    title: if c.title.is_empty() { t(LANG, "chats.untitled") } else { c.title.clone() },
                    dot: panel.dot(&c.id),
                    files: chat.map_or(0, |ch| ch.edited_files()),
                    copy: self.copy_branch(&c.id),
                    waiting,
                }
            })
            .collect()
    }

    fn render_card(&self, i: usize, card: Card, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let open_id = card.id.clone();
        let mut meta = Vec::new();
        if let Some(b) = &card.copy {
            meta.push(format!("🌳 {b}"));
        }
        if card.files > 0 {
            meta.push(tf(LANG, "board.files", &[("n", &card.files.to_string())]));
        }
        if card.dot == ChatDot::Error {
            meta.push(t(LANG, "chats.cut"));
        }
        let need = card.waiting.is_some();
        let buttons = card.waiting.clone().map(|(tool, what, once)| {
            let chat = card.id.clone();
            let (c1, t1, c2, t2) = (chat.clone(), tool.clone(), chat, tool);
            v_flex()
                .gap_1()
                .child(div().text_size(px(11.5)).text_color(theme.secondary_foreground).child(what))
                .child(
                    h_flex()
                        .gap_1()
                        .children(once.map(|o| {
                            Button::new(("board-ok", i)).xsmall().label(format!("✓ {}", t(LANG, "ai.accept"))).on_click(cx.listener(move |this, _, _, cx| this.answer_permission_in(&c1, &t1, Some(o.clone()), cx)))
                        }))
                        .child(Button::new(("board-no", i)).xsmall().ghost().label(t(LANG, "ai.reject")).on_click(cx.listener(move |this, _, _, cx| this.answer_permission_in(&c2, &t2, None, cx)))),
                )
        });
        v_flex()
            .id(("board-card", i))
            .p_2()
            .gap_1()
            .rounded(px(10.))
            .border_1()
            .border_color(if need { theme.warning.opacity(0.5) } else { theme.border })
            .bg(theme.popover)
            .cursor_pointer()
            .hover(|s| s.border_color(theme.window_border))
            .child(div().text_size(px(12.5)).text_color(theme.foreground).overflow_hidden().text_ellipsis().whitespace_nowrap().child(card.title.clone()))
            .when(!meta.is_empty(), |d| d.child(div().text_size(px(11.)).font_family(theme.mono_font_family.clone()).text_color(theme.muted_foreground).child(meta.join(" · "))))
            .children(buttons)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.board_open = false;
                this.open_chat(&open_id, window, cx);
            }))
            .into_any_element()
    }

    pub(super) fn render_board(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let cards = self.board_cards(cx);
        let column = |key: &str, color: Hsla, list: Vec<(usize, Card)>, this: &Self, cx: &mut Context<Self>| {
            let n = list.len();
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_2()
                .child(
                    h_flex()
                        .justify_between()
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.muted_foreground)
                        .child(t(LANG, key).to_uppercase())
                        .child(div().text_color(color).child(n.to_string())),
                )
                .children(list.into_iter().map(|(i, c)| this.render_card(i, c, cx)))
        };
        let pick = |f: &dyn Fn(&Card) -> bool| cards.iter().cloned().enumerate().filter(|(_, c)| f(c)).collect::<Vec<_>>();
        let working = pick(&|c| c.dot == ChatDot::Busy);
        let need = pick(&|c| c.dot == ChatDot::NeedsYou);
        let done = pick(&|c| matches!(c.dot, ChatDot::Done | ChatDot::Error) || (c.dot == ChatDot::Idle && c.files > 0));
        let quiet = pick(&|c| c.dot == ChatDot::Idle && c.files == 0);
        v_flex()
            .id("board")
            .size_full()
            .p_4()
            .gap_3()
            .overflow_y_scroll()
            .bg(theme.background)
            .child(
                h_flex()
                    .child(div().flex_1().text_base().font_weight(FontWeight::SEMIBOLD).text_color(theme.foreground).child(t(LANG, "board.title")))
                    .child(Button::new("board-new").xsmall().ghost().label(t(LANG, "chats.new")).on_click(cx.listener(|this, _, window, cx| {
                        this.board_open = false;
                        this.new_chat(window, cx);
                    })))
                    .child(Button::new("board-close").xsmall().ghost().label("✕").on_click(cx.listener(|this, _, _, cx| this.toggle_board(cx)))),
            )
            .when(cards.is_empty(), |d| d.child(div().text_sm().text_color(theme.muted_foreground).child(t(LANG, "chats.empty"))))
            .child(
                h_flex()
                    .items_start()
                    .gap_3()
                    .child(column("board.working", theme.yellow, working, self, cx))
                    .child(column("board.need", theme.warning, need, self, cx))
                    .child(column("board.done", theme.green, done, self, cx))
                    .child(column("board.quiet", theme.muted_foreground, quiet, self, cx)),
            )
            .into_any_element()
    }
}
