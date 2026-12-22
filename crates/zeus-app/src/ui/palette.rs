//! Command palette (Ctrl+K or Ctrl+Shift+P): commands, recent projects and chats in one box.
//! Type part of a name, ↑↓ to pick, Enter to run, Esc to close.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use zeus_core::{t, Lang};

use crate::model::commands::{filter, spec, CommandId};

const LANG: Lang = Lang::Es;
const MAX_ROWS: usize = 60;

/// One row of the palette.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteItem {
    Command(CommandId),
    /// A recent project folder.
    Project(std::path::PathBuf),
    /// A chat of the open project, by id.
    Chat(String),
    /// A side section (Planes, Servidores…) by id, or "board" for the agents.
    Panel(&'static str),
    /// A file of the open project.
    File(std::path::PathBuf),
}

pub enum PaletteEvent {
    Pick(PaletteItem),
    Close,
}

impl EventEmitter<PaletteEvent> for CommandPalette {}

pub struct CommandPalette {
    input: Entity<InputState>,
    /// What can be picked right now, with its label.
    labels: Vec<(PaletteItem, String)>,
    shown: Vec<PaletteItem>,
    selected: usize,
    _subs: Vec<Subscription>,
}

impl CommandPalette {
    /// `extra`: recent projects and chats, already labelled ("📁 mi-proyecto", "💬 Fix login").
    pub fn new(available: Vec<CommandId>, extra: Vec<(PaletteItem, String)>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t(LANG, "palette.placeholder")));
        let subs = vec![cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, _, cx| match ev {
            InputEvent::Change => {
                let q = this.input.read(cx).value().to_string();
                this.shown = filter(&q, &this.labels);
                this.selected = 0;
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.run_selected(cx),
            _ => {}
        })];
        let mut labels: Vec<(PaletteItem, String)> = available.into_iter().map(|id| (PaletteItem::Command(id), t(LANG, spec(id).label_key))).collect();
        labels.extend(extra);
        let shown = filter("", &labels);
        input.update(cx, |s, cx| s.focus(window, cx));
        CommandPalette { input, labels, shown, selected: 0, _subs: subs }
    }

    fn run_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(item) = self.shown.get(self.selected).cloned() {
            cx.emit(PaletteEvent::Pick(item));
        }
    }

    fn on_key(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match ev.keystroke.key.as_str() {
            "down" if !self.shown.is_empty() => {
                self.selected = (self.selected + 1) % self.shown.len().min(MAX_ROWS);
                cx.stop_propagation();
                cx.notify();
            }
            "up" if !self.shown.is_empty() => {
                let n = self.shown.len().min(MAX_ROWS);
                self.selected = (self.selected + n - 1) % n;
                cx.stop_propagation();
                cx.notify();
            }
            "escape" => {
                cx.stop_propagation();
                cx.emit(PaletteEvent::Close);
            }
            _ => {}
        }
    }
}

impl Render for CommandPalette {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        // Only the best rows are drawn: a project can bring thousands of files.
        let rows = self.shown.iter().take(MAX_ROWS).enumerate().map(|(i, item)| {
            let (label, shortcut) = match item {
                PaletteItem::Command(id) => (t(LANG, spec(*id).label_key), spec(*id).shortcut),
                other => (self.labels.iter().find(|(x, _)| x == other).map(|(_, l)| l.clone()).unwrap_or_default(), None),
            };
            let pick = item.clone();
            h_flex()
                .id(("palette-row", i))
                .px_2()
                .py_1()
                .rounded_sm()
                .justify_between()
                .cursor_pointer()
                .when(i == self.selected, |d| d.bg(theme.accent))
                .hover(|d| d.bg(theme.list_hover))
                .child(label)
                .children(shortcut.map(|k| div().text_xs().text_color(theme.muted_foreground).child(k)))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(PaletteEvent::Pick(pick.clone()))))
        });
        v_flex()
            .w(px(520.))
            .max_h(px(420.))
            .p_2()
            .gap_1()
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .shadow_lg()
            .capture_key_down(cx.listener(Self::on_key))
            .child(Input::new(&self.input).small())
            .child(
                v_flex()
                    .id("palette-list")
                    .overflow_y_scroll()
                    .text_sm()
                    .children(rows)
                    .when(self.shown.is_empty(), |d| d.child(div().p_2().text_color(theme.muted_foreground).child(t(LANG, "palette.none")))),
            )
    }
}
