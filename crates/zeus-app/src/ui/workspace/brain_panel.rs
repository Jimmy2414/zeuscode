//! 🧠 Cerebro: the open project's note from the user's Obsidian vault, its "Estado actual", and
//! shortcuts that ask Claude to read it or to log what was learned (Claude writes, ZeusCode reads).

use super::*;
use crate::model::brain::{current_state, find_project_note, project_notes, vault_dir};

/// What the 🧠 panel shows: the note and its latest state bullets.
#[derive(Clone, Debug, Default)]
pub(crate) struct BrainView {
    pub note: Option<PathBuf>,
    pub state: Vec<String>,
    pub vault: Option<PathBuf>,
}

/// `obsidian://open?path=…`, percent-encoded.
fn obsidian_url(path: &Path) -> String {
    let mut out = String::from("obsidian://open?path=");
    for b in path.to_string_lossy().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

impl Workspace {
    pub(super) fn refresh_brain(&mut self, cx: &mut Context<Self>) {
        let folder = self.root.as_ref().and_then(|r| r.file_name()).map(|n| n.to_string_lossy().into_owned());
        cx.spawn(async move |this, cx| {
            let view = cx
                .background_executor()
                .spawn(async move {
                    let vault = vault_dir();
                    let note = vault.as_ref().zip(folder.as_ref()).and_then(|(v, f)| find_project_note(&project_notes(v), f));
                    let state = note.as_ref().and_then(|n| std::fs::read_to_string(n).ok()).map(|t| current_state(&t, 4)).unwrap_or_default();
                    BrainView { note, state, vault }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.brain = view;
                cx.notify();
            });
        })
        .detach();
    }

    fn brain_ask(&mut self, key: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let note = self.brain.note.as_ref().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let vault = self.brain.vault.as_ref().map(|v| v.to_string_lossy().into_owned()).unwrap_or_default();
        let ask = tf(LANG, key, &[("note", &note), ("vault", &vault)]);
        self.assistant_open = true;
        self.ensure_active_chat(window, cx);
        self.ensure_agent(window, cx);
        self.assistant.update(cx, |p, cx| p.set_input_text(&ask, window, cx));
        cx.notify();
    }

    pub(super) fn render_brain(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(note) = self.brain.note.clone() else {
            let key = if self.brain.vault.is_none() { "brain.no_vault" } else { "brain.no_note" };
            return div().px_3().py_2().text_xs().text_color(theme.muted_foreground).child(t(LANG, key)).into_any_element();
        };
        let name = note.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let url = obsidian_url(&note);
        v_flex()
            .id("brain")
            .size_full()
            .overflow_y_scroll()
            .px_3()
            .py_2()
            .gap_2()
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(theme.foreground).child(name))
            .child(div().text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(theme.muted_foreground).child(t(LANG, "brain.state").to_uppercase()))
            .children(self.brain.state.iter().map(|b| div().text_size(px(12.)).text_color(theme.secondary_foreground).child(format!("• {b}"))))
            .child(
                v_flex()
                    .pt_2()
                    .gap_1()
                    .child(Button::new("brain-chat").small().primary().label(t(LANG, "brain.to_chat")).on_click(cx.listener(|this, _, window, cx| this.brain_ask("brain.ask_read", window, cx))))
                    .child(Button::new("brain-log").small().ghost().label(t(LANG, "brain.log")).on_click(cx.listener(|this, _, window, cx| this.brain_ask("brain.ask_log", window, cx))))
                    .child(Button::new("brain-open").small().ghost().label(t(LANG, "brain.open")).on_click(move |_, _, cx| cx.open_url(&url))),
            )
            .into_any_element()
    }
}
