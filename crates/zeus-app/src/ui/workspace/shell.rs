//! The editor's frame drawn like the product page's mockup: the tab strip above the editor, the
//! left panel (compact tabs and a section title) and the file tree.

use super::*;
use crate::model::files::{file_tint, FileTint};
use gpui_kit::component::Icon;

/// Tree indent per level.
const TREE_INDENT: f32 = 14.;
/// Longest a tab grows before its name is cut with "…".
const TAB_MAX_W: f32 = 180.;

/// A compact text tab with a 2 px yellow underline when active (left panel and bottom panel headers).
pub(super) fn underline_tab(id: impl Into<ElementId>, label: String, active: bool, theme: &gpui_kit::component::Theme) -> Stateful<Div> {
    let fg = theme.foreground;
    h_flex()
        .id(id)
        .h_full()
        .px_2()
        .gap_1()
        .text_xs()
        .cursor_pointer()
        .border_b_2()
        .border_color(if active { theme.yellow } else { transparent_black() })
        .text_color(if active { theme.foreground } else { theme.muted_foreground })
        .hover(move |s| s.text_color(fg))
        .child(label)
}

impl Workspace {
    /// Switches the left panel to `tab`; clicking the open one folds the panel (like VS Code).
    fn pick_left(&mut self, tab: LeftTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.left == tab && self.left_open {
            self.left_open = false;
        } else {
            self.left = tab;
            self.left_open = true;
        }
        match tab {
            LeftTab::Search => self.search.update(cx, |s, cx| s.focus(window, cx)),
            LeftTab::Git => self.git.update(cx, |g, cx| g.refresh(cx)),
            LeftTab::Plans => self.refresh_plans(cx),
            LeftTab::Brain => self.refresh_brain(cx),
            LeftTab::Supabase => self.refresh_supabase(cx),
            LeftTab::Api => self.refresh_api(cx),
            LeftTab::Linear => self.refresh_linear(cx),
            _ => {}
        }
        cx.notify();
    }

    /// The icon column at the far left, as in the redesign: one button per section, with counts.
    pub(super) fn render_rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let waiting = self.chats.chats.iter().filter(|c| self.assistant.read(cx).dot(&c.id) == crate::model::chat::ChatDot::NeedsYou).count();
        let changes = self.git.read(cx).count();
        let items: [(LeftTab, &str, &str, usize, Hsla); 7] = [
            (LeftTab::Chats, "💬", "chats.title", waiting, theme.warning),
            (LeftTab::Files, "📁", "panel.files", 0, theme.yellow),
            (LeftTab::Search, "🔎", "search.title", 0, theme.yellow),
            (LeftTab::Git, "🌿", "git.title", changes, theme.yellow),
            (LeftTab::Plans, "📋", "plans.title", 0, theme.yellow),
            (LeftTab::Servers, "🔌", "servers.title", self.servers.len(), theme.cyan),
            (LeftTab::Brain, "🧠", "brain.title", 0, theme.yellow),
        ];
        let button = |id: &'static str, icon: &'static str, tip: String, on: bool, badge: usize, badge_color: Hsla| {
            div()
                .id(id)
                .relative()
                .size(px(34.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .text_size(px(16.))
                .cursor_pointer()
                .when(on, |d| d.bg(theme.list_active).border_l_2().border_color(theme.yellow))
                .when(!on, |d| d.opacity(0.65).hover(|s| s.opacity(1.).bg(theme.secondary)))
                .child(icon)
                .when(badge > 0, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top(px(-2.))
                            .right(px(-3.))
                            .px(px(4.))
                            .rounded(px(6.))
                            .bg(badge_color)
                            .text_color(rgb(0x1a1300))
                            .text_size(px(9.))
                            .font_weight(FontWeight::BOLD)
                            .child(badge.to_string()),
                    )
                })
                .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
        };
        let ids = ["rail-chats", "rail-files", "rail-search", "rail-git", "rail-plans", "rail-servers", "rail-brain"];
        let need_total = waiting;
        v_flex()
            .w(px(46.))
            .h_full()
            .flex_none()
            .items_center()
            .py_2()
            .gap_1()
            .bg(theme.title_bar)
            .border_r_1()
            .border_color(theme.border)
            .child(button("rail-board", "🤖", t(LANG, "board.title"), self.board_open, need_total, theme.warning).on_click(cx.listener(|this, _, _, cx| this.toggle_board(cx))))
            .child(div().w(px(22.)).h(px(1.)).my_1().bg(theme.border))
            .children(items.into_iter().zip(ids).map(|((tab, icon, key, badge, color), id)| {
                let on = self.left_open && self.left == tab;
                button(id, icon, t(LANG, key), on, badge, color).on_click(cx.listener(move |this, _, window, cx| this.pick_left(tab, window, cx)))
            }))
            .child({
                let on = self.left_open && self.left == LeftTab::Api;
                button("rail-api", "🌐", t(LANG, "api.title"), on, 0, theme.yellow).on_click(cx.listener(|this, _, window, cx| this.pick_left(LeftTab::Api, window, cx)))
            })
            .child({
                let on = self.left_open && self.left == LeftTab::Linear;
                button("rail-linear", "🎫", t(LANG, "linear.title"), on, 0, theme.yellow).on_click(cx.listener(|this, _, window, cx| this.pick_left(LeftTab::Linear, window, cx)))
            })
            .when(self.has_supabase(), |d| {
                let on = self.left_open && self.left == LeftTab::Supabase;
                d.child(button("rail-supabase", "🗄", t(LANG, "supa.title"), on, self.supa.warnings.len(), theme.warning).on_click(cx.listener(|this, _, window, cx| this.pick_left(LeftTab::Supabase, window, cx))))
            })
            .child(div().flex_1())
            .child(button("rail-components", "⚙", t(LANG, "comp.title"), self.components.is_some(), 0, theme.yellow).on_click(cx.listener(|this, _, window, cx| this.open_components(Vec::new(), window, cx))))
    }

    pub(super) fn render_left(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        // Section title as on the page: emoji, uppercase, small and dim; the project name on the right.
        let (emoji, key) = match self.left {
            LeftTab::Chats => ("💬", "chats.title"),
            LeftTab::Servers => ("🔌", "servers.title"),
            LeftTab::Plans => ("📋", "plans.title"),
            LeftTab::Brain => ("🧠", "brain.title"),
            LeftTab::Supabase => ("🗄", "supa.title"),
            LeftTab::Api => ("🌐", "api.title"),
            LeftTab::Linear => ("🎫", "linear.title"),
            LeftTab::Files => ("📁", "panel.files"),
            LeftTab::Search => ("🔎", "search.title"),
            LeftTab::Git => ("🌿", "git.title"),
        };
        let project = self.root.as_ref().and_then(|r| r.file_name()).map(|n| n.to_string_lossy().into_owned());
        let title = h_flex()
            .px_3()
            .pt_3()
            .pb_1()
            .gap_2()
            .flex_none()
            .child(
                div()
                    .flex_none()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.muted_foreground)
                    .child(format!("{emoji} {}", t(LANG, key).to_uppercase())),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(px(10.5))
                    .text_color(theme.muted_foreground)
                    .children(project),
            )
            .when(self.left == LeftTab::Chats && self.root.is_some() && self.codex_found, |h| {
                let view = cx.entity();
                h.child(
                    Button::new("left-new-chat-menu").ghost().xsmall().label(t(LANG, "chats.new")).dropdown_menu(move |menu, _, _| {
                        let (a, b) = (view.clone(), view.clone());
                        menu.item(PopupMenuItem::new("Claude").on_click(move |_, window, cx| {
                            a.update(cx, |this, cx| this.new_chat_with(crate::model::chats::AgentKind::Claude, window, cx));
                        }))
                        .item(PopupMenuItem::new("Codex").on_click(move |_, window, cx| {
                            b.update(cx, |this, cx| this.new_chat_with(crate::model::chats::AgentKind::Codex, window, cx));
                        }))
                    }),
                )
            })
            .when(self.left == LeftTab::Chats && self.root.is_some() && !self.codex_found, |h| {
                h.child(
                    div()
                        .id("left-new-chat")
                        .flex_none()
                        .px_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .hover(|s| s.text_color(theme.foreground).bg(theme.secondary))
                        .child(t(LANG, "chats.new"))
                        .on_click(cx.listener(|this, _, window, cx| this.new_chat(window, cx))),
                )
            })
            .when(self.left == LeftTab::Files && self.root.is_some(), |h| {
                h.child(
                    div()
                        .id("left-view")
                        .flex_none()
                        .px_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .hover(|s| s.text_color(theme.foreground).bg(theme.secondary))
                        .child(format!("🌳 {}", t(LANG, "map.short")))
                        .on_click(cx.listener(|this, _, window, cx| this.toggle_map(window, cx))),
                )
            });
        v_flex().size_full().child(title).child(self.render_left_body(cx))
    }

    /// What the side panel shows for the chosen section.
    fn render_left_body(&self, cx: &mut Context<Self>) -> AnyElement {
        match self.left {
            LeftTab::Servers => div().flex_1().min_h_0().child(self.render_servers(cx)).into_any_element(),
            LeftTab::Plans => div().flex_1().min_h_0().child(self.render_plans(cx)).into_any_element(),
            LeftTab::Brain => div().flex_1().min_h_0().child(self.render_brain(cx)).into_any_element(),
            LeftTab::Supabase => div().flex_1().min_h_0().child(self.render_supabase(cx)).into_any_element(),
            LeftTab::Api => div().flex_1().min_h_0().child(self.render_api(cx)).into_any_element(),
            LeftTab::Linear => div().flex_1().min_h_0().child(self.render_linear(cx)).into_any_element(),
            LeftTab::Chats => {
                let rows = self.chat_rows(cx);
                let renaming = self.renaming.as_ref().map(|(id, input)| (id.as_str(), input));
                div().flex_1().min_h_0().child(crate::ui::chat_list::render_chat_list(&rows, renaming, cx)).into_any_element()
            }
            LeftTab::Files => div().flex_1().min_h_0().px_1().child(self.render_tree(cx)).into_any_element(),
            LeftTab::Search => div().flex_1().min_h_0().child(self.search.clone()).into_any_element(),
            LeftTab::Git => div().flex_1().min_h_0().child(self.git.clone()).into_any_element(),
        }
    }

    pub(super) fn render_tree(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let open = self.tabs.active().map(|t| t.path.clone());
        let plain = self.settings.ui_mode != UiMode::Full;
        tree(&self.tree_state, move |ix, entry, _selected, _window, cx| {
            view.update(cx, |_, cx| {
                let theme = cx.theme().clone();
                let item = entry.item();
                let active = !entry.is_folder() && open.as_ref().is_some_and(|p| p.as_path() == Path::new(item.id.as_str()));
                let lead = if plain && !entry.is_folder() {
                    // Calma/Foco: no file icons; a small dot marks the open file.
                    div().w(px(10.)).flex_none().flex().justify_center().child(div().size(px(4.)).rounded_full().when(active, |d| d.bg(theme.yellow))).into_any_element()
                } else if entry.is_folder() {
                    div()
                        .w(px(10.))
                        .flex_none()
                        .text_color(theme.muted_foreground)
                        .child(if entry.is_expanded() { "▾" } else { "▸" })
                        .into_any_element()
                } else {
                    let color = match file_tint(&item.label) {
                        FileTint::Cyan => theme.cyan,
                        FileTint::Yellow => theme.yellow,
                        FileTint::Orange => theme.warning,
                        FileTint::Violet => theme.magenta,
                        FileTint::Green => theme.green,
                        FileTint::Muted | FileTint::Plain => theme.muted_foreground,
                    };
                    Icon::new(IconName::File).size_3p5().flex_none().text_color(color).into_any_element()
                };
                ListItem::new(ix)
                    .w_full()
                    .py(px(4.))
                    .px(px(9.))
                    .pl(px(TREE_INDENT) * entry.depth() + px(9.))
                    .rounded(px(7.))
                    .text_sm()
                    .text_color(if active { theme.foreground } else { theme.secondary_foreground })
                    .when(active && !plain, |l| l.bg(theme.list_active).border_l_2().border_color(theme.yellow))
                    .child(
                        h_flex()
                            .gap_2()
                            .min_w_0()
                            .child(lead)
                            .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(item.label.clone())),
                    )
                    .on_click(cx.listener({
                        let item = item.clone();
                        move |this, _, window, cx| {
                            if !item.is_folder() {
                                this.open_file(PathBuf::from(item.id.as_str()), window, cx);
                            }
                        }
                    }))
            })
        })
    }

    /// The strip above the editor (the page's `.mtop`): three dots, then the tabs. The active tab
    /// takes the editor's background so it merges with it; the strip scrolls sideways, never wraps.
    pub(super) fn render_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let active = self.tabs.active_index();
        let dots = h_flex().gap(px(6.)).px_3().flex_none().children((0..3).map(|_| div().size(px(11.)).rounded_full().bg(theme.border)));
        let tabs = self.tabs.tabs().iter().enumerate().map(|(ix, tab)| {
            let is_active = Some(ix) == active;
            let name = tab.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let group: SharedString = format!("tab-{ix}").into();
            h_flex()
                .id(("tab", ix))
                .group(group.clone())
                .flex_none()
                .max_w(px(TAB_MAX_W))
                .h(px(30.))
                .mt(px(6.))
                .pl_3()
                .pr_1()
                .gap_1()
                .text_sm()
                .cursor_pointer()
                .rounded_t(px(6.))
                .when(is_active, |h| h.bg(theme.background).text_color(theme.foreground))
                .when(!is_active, |h| h.text_color(theme.muted_foreground).hover(|s| s.text_color(theme.secondary_foreground)))
                .when(tab.dirty, |h| h.child(div().flex_none().text_color(theme.yellow).child("●")))
                .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(name))
                .child(
                    div()
                        .id(("tab-close", ix))
                        .flex_none()
                        .size(px(16.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_sm()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .when(!is_active, |d| d.opacity(0.).group_hover(group.clone(), |s| s.opacity(1.)))
                        .hover(|s| s.bg(theme.secondary).text_color(theme.foreground))
                        .child("×")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.stash_active(cx);
                            this.close_tab(ix, window, cx);
                        })),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.stash_active(cx);
                    this.tabs.set_active(ix);
                    this.show_active_tab(window, cx);
                }))
        });
        h_flex()
            .h(px(36.))
            .flex_none()
            .bg(theme.title_bar)
            .border_b_1()
            .border_color(theme.border)
            .child(dots)
            .child(div().id("tab-strip").flex_1().min_w_0().h_full().overflow_x_scroll().child(h_flex().h_full().items_start().children(tabs)))
    }
}


/// The name of a side section for the Calma header and Ctrl+K.
pub(super) fn left_label(tab: LeftTab) -> String {
    let key = match tab {
        LeftTab::Chats => "chats.title",
        LeftTab::Servers => "servers.title",
        LeftTab::Plans => "plans.title",
        LeftTab::Brain => "brain.title",
        LeftTab::Supabase => "supa.title",
        LeftTab::Api => "api.title",
        LeftTab::Linear => "linear.title",
        LeftTab::Files => "panel.files",
        LeftTab::Search => "search.title",
        LeftTab::Git => "git.title",
    };
    t(LANG, key)
}

/// The sections the palette (Ctrl+K) can open, by id.
pub(super) const PANELS: [(&str, LeftTab); 10] = [
    ("files", LeftTab::Files),
    ("search", LeftTab::Search),
    ("git", LeftTab::Git),
    ("chats", LeftTab::Chats),
    ("plans", LeftTab::Plans),
    ("servers", LeftTab::Servers),
    ("brain", LeftTab::Brain),
    ("api", LeftTab::Api),
    ("linear", LeftTab::Linear),
    ("supabase", LeftTab::Supabase),
];

impl Workspace {
    /// Opens a side section from the palette (never folds it, unlike a second click).
    pub(super) fn open_left(&mut self, tab: LeftTab, window: &mut Window, cx: &mut Context<Self>) {
        self.left_open = false;
        self.pick_left(tab, window, cx);
    }

    /// The side panel: in Completa with its title; in Calma/Foco with the sections written as words.
    pub(super) fn render_left_box(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.settings.ui_mode == UiMode::Full {
            return self.render_left(cx).into_any_element();
        }
        let theme = cx.theme().clone();
        let main = [LeftTab::Files, LeftTab::Search, LeftTab::Git, LeftTab::Chats];
        let changes = self.git.read(cx).count();
        let waiting = self.chats.chats.iter().filter(|c| self.assistant.read(cx).dot(&c.id) == crate::model::chat::ChatDot::NeedsYou).count();
        let merging = self.git.read(cx).merge_state().is_some();
        let word = |id: (&'static str, usize), label: String, on: bool, badge: Option<(String, Hsla)>| {
            h_flex()
                .id(id)
                .flex_none()
                .gap(px(3.))
                .cursor_pointer()
                .text_color(if on { theme.foreground } else { theme.muted_foreground })
                .hover(|s| s.text_color(theme.foreground))
                .child(label)
                .children(badge.map(|(b, c)| div().text_size(px(10.)).text_color(c).child(b)))
        };
        let mut row = h_flex().px(px(18.)).pt_1().pb_3().gap(px(12.)).flex_none().text_size(px(11.5));
        for (i, tab) in main.into_iter().enumerate() {
            let badge = match tab {
                LeftTab::Git if merging => Some(("!".to_string(), theme.danger)),
                LeftTab::Git if changes > 0 => Some((changes.to_string(), theme.muted_foreground)),
                LeftTab::Chats if waiting > 0 => Some((waiting.to_string(), theme.warning)),
                _ => None,
            };
            row = row.child(word(("left-word", i), left_label(tab), self.left == tab, badge).on_click(cx.listener(move |this, _, window, cx| this.open_left(tab, window, cx))));
        }
        // Another section opened from Ctrl+K shows as a fifth word while it is open.
        if !main.contains(&self.left) {
            row = row.child(word(("left-word", 9), left_label(self.left), true, None));
        }
        let view = cx.entity();
        let peek = self.left_peek;
        v_flex()
            .id("left-box")
            .size_full()
            .when(peek, |d| {
                d.on_hover(move |hovered, _, cx| {
                    if !*hovered {
                        view.update(cx, |this, cx| {
                            if this.left_peek {
                                this.left_peek = false;
                                this.left_open = false;
                                cx.notify();
                            }
                        });
                    }
                })
            })
            .child(row)
            .child(self.render_left_body(cx))
            .into_any_element()
    }

    /// Foco: a thin strip at the left edge; the mouse on it shows the side panel.
    pub(super) fn render_peek_edge(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        div()
            .id("peek-edge")
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .w(px(6.))
            .hover(|s| s.bg(theme.yellow.opacity(0.25)))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if *hovered && !this.left_open {
                    this.left_open = true;
                    this.left_peek = true;
                    cx.notify();
                }
            }))
    }

    /// The path of the open file relative to the project, split for the top line.
    fn crumbs(&self) -> (String, Vec<String>) {
        let project = self.root.as_ref().and_then(|r| r.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| t(LANG, "project.none"));
        let parts = match (self.tabs.active(), self.root.as_ref()) {
            (Some(tab), Some(root)) => tab.path.strip_prefix(root).unwrap_or(&tab.path).components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect(),
            (Some(tab), None) => tab.path.file_name().map(|n| vec![n.to_string_lossy().into_owned()]).unwrap_or_default(),
            _ => Vec::new(),
        };
        (project, parts)
    }

    /// Calma/Foco: one quiet line in place of the menu bar and the status bar — where you are, ▶,
    /// errors, branch, Claude, and Ctrl+K for everything else.
    pub(super) fn render_topline(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (project, parts) = self.crumbs();
        let n = parts.len();
        let merging = self.git.read(cx).merge_state().is_some();
        let crumbs = h_flex()
            .flex_none()
            .max_w(relative(0.45))
            .min_w_0()
            .overflow_hidden()
            .gap_1()
            .text_sm()
            .text_color(theme.muted_foreground)
            .child(
                div()
                    .id("top-project")
                    .flex_none()
                    .cursor_pointer()
                    .hover(|s| s.text_color(theme.foreground))
                    .child(project)
                    .on_click(cx.listener(|this, _, window, cx| this.on_open_palette(&OpenPalette, window, cx))),
            )
            .children(parts.into_iter().enumerate().map(|(i, p)| {
                let (sep, fg) = (theme.muted_foreground.opacity(0.6), theme.foreground);
                let last = i + 1 == n;
                h_flex()
                    .gap_1()
                    .flex_none()
                    .child(div().text_color(sep).child("/"))
                    .child(div().when(last, |d| d.text_color(fg)).child(p))
            }));
        let dirty = self.tabs.active().is_some_and(|t| t.dirty);
        h_flex()
            .w_full()
            .h(px(38.))
            .flex_none()
            .px(px(18.))
            .gap(px(18.))
            .child(crumbs)
            .when(dirty, |h| h.child(div().flex_none().size(px(6.)).rounded_full().bg(theme.yellow)))
            .when(merging, |h| {
                h.child(
                    div()
                        .id("top-merging")
                        .flex_none()
                        .text_xs()
                        .cursor_pointer()
                        .text_color(theme.danger)
                        .child(t(LANG, "ui.merging"))
                        .on_click(cx.listener(|this, _, window, cx| this.open_left(LeftTab::Git, window, cx))),
                )
            })
            .child(div().flex_1().min_w_0().child(self.render_status(true, cx)))
            .child(
                div()
                    .id("top-palette")
                    .flex_none()
                    .text_xs()
                    .cursor_pointer()
                    .text_color(theme.muted_foreground.opacity(0.7))
                    .hover(|s| s.text_color(theme.foreground))
                    .child("Ctrl+K")
                    .on_click(cx.listener(|this, _, window, cx| this.on_open_palette(&OpenPalette, window, cx))),
            )
    }

    /// Calma: the open files as plain words; the active one bright, a yellow dot when unsaved.
    pub(super) fn render_tabs_plain(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let active = self.tabs.active_index();
        let tabs = self.tabs.tabs().iter().enumerate().map(|(ix, tab)| {
            let is_active = Some(ix) == active;
            let name = tab.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let group: SharedString = format!("ptab-{ix}").into();
            h_flex()
                .id(("ptab", ix))
                .group(group.clone())
                .flex_none()
                .max_w(px(TAB_MAX_W))
                .gap_1()
                .cursor_pointer()
                .text_color(if is_active { theme.foreground } else { theme.muted_foreground })
                .hover(|s| s.text_color(theme.foreground))
                .when(tab.dirty, |h| h.child(div().flex_none().size(px(5.)).rounded_full().bg(theme.yellow)))
                .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(name))
                .child(
                    div()
                        .id(("ptab-close", ix))
                        .flex_none()
                        .text_color(theme.muted_foreground)
                        .opacity(0.)
                        .group_hover(group.clone(), |s| s.opacity(1.))
                        .hover(|s| s.text_color(theme.foreground))
                        .child("×")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.stash_active(cx);
                            this.close_tab(ix, window, cx);
                        })),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.stash_active(cx);
                    this.tabs.set_active(ix);
                    this.show_active_tab(window, cx);
                }))
        });
        h_flex()
            .id("plain-tabs")
            .w_full()
            .h(px(26.))
            .flex_none()
            .px(px(18.))
            .gap(px(16.))
            .text_xs()
            .overflow_x_scroll()
            .children(tabs)
    }

    /// Foco: one small line over the code — the file, and the other open files as dim words.
    pub(super) fn render_focus_line(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let active = self.tabs.active_index();
        let others = self.tabs.tabs().iter().enumerate().filter(|(ix, _)| Some(*ix) != active).map(|(ix, tab)| {
            let name = tab.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            div()
                .id(("ftab", ix))
                .flex_none()
                .cursor_pointer()
                .text_color(theme.muted_foreground.opacity(0.6))
                .hover(|s| s.text_color(theme.foreground))
                .child(name)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.stash_active(cx);
                    this.tabs.set_active(ix);
                    this.show_active_tab(window, cx);
                }))
        });
        h_flex().flex_none().pt_2().pb_3().pl(px(46.)).gap(px(14.)).text_xs().text_color(theme.muted_foreground).children(others)
    }

    /// Shows the Foco shortcuts hint for a few seconds.
    pub(super) fn show_focus_hint(&mut self, cx: &mut Context<Self>) {
        let until = std::time::Instant::now() + Duration::from_secs(5);
        self.focus_hint_until = Some(until);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(5100)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    pub(super) fn render_focus_hint(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.settings.ui_mode != UiMode::Focus || !self.focus_hint_until.is_some_and(|t| std::time::Instant::now() < t) {
            return None;
        }
        let theme = cx.theme().clone();
        Some(
            div()
                .absolute()
                .bottom(px(14.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(div().px_3().py_1().rounded(px(6.)).bg(theme.popover).text_xs().text_color(theme.muted_foreground).child(t(LANG, "ui.focus_hint")))
                .into_any_element(),
        )
    }
}
