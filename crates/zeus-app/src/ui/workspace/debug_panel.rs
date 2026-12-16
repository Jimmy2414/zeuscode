//! 🐞 The JS debugger, with Visual Studio's keys: F9 breakpoint, F5 start / continue, F10 step
//! over, F11 step into, Shift+F11 step out, Shift+F5 stop. Breakpoints are red dots in the gutter,
//! the paused line is a yellow band; the bottom panel shows the variables and the call stack.

use std::cell::RefCell;
use std::ops::Range;
use std::sync::mpsc::{Receiver, TryRecvError};

use gpui_kit::component::input::{LineDecoration, LineDecorationProvider, RangeDecoration, RangeDecorationCollection, RangeDecorationStyle, RopeExt as _};
use zeus_debug::{DebugEvent, DebugSession, Frame, Var};

use super::*;
use crate::model::debug::can_debug;

/// What the editor paints for the debugger in the open file.
#[derive(Default)]
pub(crate) struct DecoState {
    /// 0-based rows with a breakpoint.
    rows: HashSet<usize>,
    /// The 0-based row where the program is paused.
    paused: Option<usize>,
}

struct DebugDecorations(Rc<RefCell<DecoState>>);

impl LineDecorationProvider for DebugDecorations {
    fn line_decorations(&self, rows: Range<usize>, cx: &App) -> Vec<LineDecoration> {
        let st = self.0.borrow();
        let theme = cx.theme();
        rows.filter_map(|r| {
            let bp = st.rows.contains(&r);
            let here = st.paused == Some(r);
            if !bp && !here {
                return None;
            }
            let mut d = LineDecoration::new(r);
            if bp {
                d = d.with_background(theme.red.opacity(0.16));
            }
            if bp {
                d = d.with_gutter_icon("icons/circle.svg", theme.red);
            }
            Some(d)
        })
        .collect()
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}

/// The debugger's state in the workspace.
#[derive(Default)]
pub(crate) struct Debugger {
    pub breakpoints: crate::model::debug::Breakpoints,
    session: Option<DebugSession>,
    rx: Option<Receiver<DebugEvent>>,
    pub frames: Vec<Frame>,
    pub vars: Vec<Var>,
    /// Scope objects of the selected frame (their variables fill `vars`).
    scopes: Vec<String>,
    pub selected: usize,
    deco: Rc<RefCell<DecoState>>,
    deco_on: bool,
    /// The paused line's yellow mark, painted over the text (the current-line band would hide a
    /// row background there, and the cursor sits on that line).
    paused_mark: Option<RangeDecorationCollection>,
}

impl Debugger {
    pub fn running(&self) -> bool {
        self.session.is_some()
    }
    pub fn paused(&self) -> bool {
        self.session.is_some() && !self.frames.is_empty()
    }
}

impl Workspace {
    /// The cursor's 1-based line in the editor.
    fn cursor_line(&self, cx: &App) -> u32 {
        let e = self.editor.read(cx);
        e.text().offset_to_point(e.selected_range().start).row as u32 + 1
    }

    /// Repaints the red dots and the yellow band for the open file.
    pub(super) fn sync_debug_marks(&mut self, cx: &mut Context<Self>) {
        let path = self.tabs.active().map(|t| t.path.clone());
        let rows: HashSet<usize> = path.as_ref().map(|p| self.debugger.breakpoints.lines(p).into_iter().map(|l| l as usize - 1).collect()).unwrap_or_default();
        let paused = self.debugger.frames.get(self.debugger.selected).filter(|f| f.path.as_ref().zip(path.as_ref()).is_some_and(|(a, b)| a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()))).map(|f| f.line as usize - 1);
        if !self.debugger.deco_on && (rows.is_empty() && paused.is_none()) {
            return;
        }
        {
            let mut st = self.debugger.deco.borrow_mut();
            st.rows = rows;
            st.paused = paused;
        }
        let theme = cx.theme().clone();
        let mark: Vec<RangeDecoration> = paused
            .map(|row| {
                let e = self.editor.read(cx);
                let text = e.text();
                let row = row.min(text.lines_len().saturating_sub(1));
                let start = text.line_start_offset(row);
                let end = text.line_end_offset(row).max(start + 1);
                vec![RangeDecoration::new(start..end).with_style(RangeDecorationStyle::Fill).with_color(theme.yellow.opacity(0.28))]
            })
            .unwrap_or_default();
        match &self.debugger.paused_mark {
            Some(c) => c.set(mark, cx),
            None if !mark.is_empty() => {
                let c = self.editor.update(cx, |e, cx| e.create_range_decorations_collection(mark, cx));
                self.debugger.paused_mark = Some(c);
            }
            None => {}
        }
        if !self.debugger.deco_on {
            self.debugger.deco_on = true;
            let provider = Rc::new(DebugDecorations(self.debugger.deco.clone()));
            self.editor.update(cx, |e, cx| {
                e.create_line_decorations_collection(provider, cx);
            });
        }
        self.editor.update(cx, |_, cx| cx.notify());
    }

    /// F9: breakpoint on the cursor's line (on or off).
    pub(super) fn on_toggle_breakpoint(&mut self, _: &ToggleBreakpoint, _: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.tabs.active().map(|t| t.path.clone()) else { return };
        let line = self.cursor_line(cx);
        let on = self.debugger.breakpoints.toggle(&path, line);
        if let Some(s) = &self.debugger.session {
            s.set_breakpoint(&path, line, on);
        }
        self.sync_debug_marks(cx);
        cx.notify();
    }

    /// F5: start debugging the open JS/TS file, or continue when paused.
    pub(super) fn on_debug_continue(&mut self, _: &DebugContinue, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(s) = &self.debugger.session {
            if !self.debugger.frames.is_empty() {
                s.resume();
            }
            return;
        }
        let Some(tab) = self.tabs.active().cloned() else { return };
        if !can_debug(&tab.path) {
            window.push_notification(t(LANG, "debug.only_js"), cx);
            return;
        }
        if tab.dirty && !self.save_tabs(Some(&tab.path), cx) {
            return;
        }
        match DebugSession::launch_node(&tab.path, self.debugger.breakpoints.all()) {
            Ok((s, rx)) => {
                self.debugger.session = Some(s);
                self.debugger.rx = Some(rx);
                self.debugger.frames.clear();
                self.debugger.vars.clear();
                self.output.lock().unwrap().clear();
                let name = tab.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.output.lock().unwrap().push_bytes(format!("{}\n", tf(LANG, "debug.started", &[("file", &name)])).as_bytes());
                self.show_output = true;
                self.bottom = BottomTab::Debug;
                self.hide_terminals(cx);
                cx.spawn_in(window, async move |this, cx| loop {
                    cx.background_executor().timer(Duration::from_millis(50)).await;
                    let go = this.update_in(cx, |this, window, cx| this.drain_debug(window, cx)).unwrap_or(false);
                    if !go {
                        break;
                    }
                })
                .detach();
            }
            Err(e) => window.push_notification(tf(LANG, "debug.failed", &[("msg", &e.to_string())]), cx),
        }
        cx.notify();
    }

    pub(super) fn on_debug_step_over(&mut self, _: &DebugStepOver, _: &mut Window, cx: &mut Context<Self>) {
        self.debug_step(|s| s.step_over(), cx);
    }
    pub(super) fn on_debug_step_into(&mut self, _: &DebugStepInto, _: &mut Window, cx: &mut Context<Self>) {
        self.debug_step(|s| s.step_into(), cx);
    }
    pub(super) fn on_debug_step_out(&mut self, _: &DebugStepOut, _: &mut Window, cx: &mut Context<Self>) {
        self.debug_step(|s| s.step_out(), cx);
    }

    fn debug_step(&mut self, f: impl Fn(&DebugSession), cx: &mut Context<Self>) {
        if let (Some(s), true) = (&self.debugger.session, self.debugger.paused()) {
            f(s);
            cx.notify();
        }
    }

    /// Shift+F5: end the program.
    pub(super) fn on_debug_stop(&mut self, _: &DebugStop, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(s) = &self.debugger.session {
            s.stop();
        }
        cx.notify();
    }

    fn select_frame(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.debugger.frames.get(i).cloned() else { return };
        self.debugger.selected = i;
        self.debugger.vars.clear();
        self.debugger.scopes = f.scopes.iter().map(|(_, o)| o.clone()).collect();
        if let Some(s) = &self.debugger.session {
            for o in &self.debugger.scopes {
                s.variables(o);
            }
        }
        if let Some(p) = f.path.clone() {
            if p.is_file() {
                self.open_file(p, window, cx);
                let pos = Position::new(f.line.saturating_sub(1), 0);
                self.editor.update(cx, |e, cx| e.set_cursor_position(pos, window, cx));
            }
        }
        self.sync_debug_marks(cx);
    }

    fn drain_debug(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(rx) = self.debugger.rx.as_ref() else { return false };
        let mut batch = Vec::new();
        let gone = loop {
            match rx.try_recv() {
                Ok(e) => batch.push(e),
                Err(TryRecvError::Empty) => break false,
                Err(TryRecvError::Disconnected) => break true,
            }
        };
        let mut ended = gone;
        for ev in batch {
            match ev {
                DebugEvent::Output(l) => self.output.lock().unwrap().push_bytes(format!("{l}\n").as_bytes()),
                DebugEvent::Paused { frames, .. } => {
                    self.debugger.frames = frames;
                    self.select_frame(0, window, cx);
                }
                DebugEvent::Resumed => {
                    self.debugger.frames.clear();
                    self.debugger.vars.clear();
                    self.sync_debug_marks(cx);
                }
                DebugEvent::Variables { object, vars } => {
                    if self.debugger.scopes.contains(&object) {
                        self.debugger.vars.extend(vars);
                    }
                }
                DebugEvent::Failed(m) => {
                    zeus_core::log::line(&format!("depurador: {m}"));
                    self.output.lock().unwrap().push_bytes(format!("{}\n", tf(LANG, "debug.failed", &[("msg", &m)])).as_bytes());
                }
                DebugEvent::Exited(code) => {
                    let c = code.map(|c| c.to_string()).unwrap_or_else(|| "?".into());
                    self.output.lock().unwrap().push_bytes(format!("{}\n", tf(LANG, "debug.ended", &[("code", &c)])).as_bytes());
                    ended = true;
                }
            }
        }
        if ended {
            self.debugger.session = None;
            self.debugger.rx = None;
            self.debugger.frames.clear();
            self.debugger.vars.clear();
            self.sync_debug_marks(cx);
        }
        cx.notify();
        !ended
    }

    /// The bottom panel's 🐞 tab: the buttons, the variables and the call stack.
    pub(super) fn render_debug(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let paused = self.debugger.paused();
        let running = self.debugger.running();
        let btn = |id: &'static str, label: String, tip: String, enabled: bool| Button::new(id).xsmall().ghost().label(label).tooltip(tip).disabled(!enabled);
        let bar = h_flex()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .child(btn("dbg-go", if running { "▶".into() } else { format!("▶ {}", t(LANG, "debug.start")) }, t(LANG, "debug.continue_tip"), !running || paused).on_click(cx.listener(|this, _, window, cx| this.on_debug_continue(&DebugContinue, window, cx))))
            .child(btn("dbg-over", "⤼".into(), t(LANG, "debug.over_tip"), paused).on_click(cx.listener(|this, _, window, cx| this.on_debug_step_over(&DebugStepOver, window, cx))))
            .child(btn("dbg-into", "↓".into(), t(LANG, "debug.into_tip"), paused).on_click(cx.listener(|this, _, window, cx| this.on_debug_step_into(&DebugStepInto, window, cx))))
            .child(btn("dbg-out", "↑".into(), t(LANG, "debug.out_tip"), paused).on_click(cx.listener(|this, _, window, cx| this.on_debug_step_out(&DebugStepOut, window, cx))))
            .child(btn("dbg-stop", "■".into(), t(LANG, "debug.stop_tip"), running).on_click(cx.listener(|this, _, window, cx| this.on_debug_stop(&DebugStop, window, cx))))
            .child(div().flex_1())
            .child(div().text_xs().text_color(theme.muted_foreground).child(if paused { t(LANG, "debug.paused") } else if running { t(LANG, "debug.running") } else { t(LANG, "debug.hint") }));
        let section = |title: String| div().px_2().pt_1().text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(theme.muted_foreground).child(title.to_uppercase());
        let vars = v_flex()
            .id("dbg-vars")
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .child(section(t(LANG, "debug.variables")))
            .children(self.debugger.vars.iter().map(|v| {
                h_flex()
                    .px_2()
                    .gap_2()
                    .font_family(theme.mono_font_family.clone())
                    .text_size(px(12.))
                    .child(div().flex_none().text_color(theme.cyan).child(v.name.clone()))
                    .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(theme.foreground).child(v.value.clone()))
            }));
        let stack = v_flex()
            .id("dbg-stack")
            .w(px(260.))
            .flex_none()
            .overflow_y_scroll()
            .border_l_1()
            .border_color(theme.border)
            .child(section(t(LANG, "debug.stack")))
            .children(self.debugger.frames.iter().enumerate().map(|(i, f)| {
                let file = f.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "node".into());
                h_flex()
                    .id(("dbg-frame", i))
                    .px_2()
                    .gap_2()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .when(i == self.debugger.selected, |d| d.bg(theme.list_active))
                    .hover(|s| s.bg(theme.secondary))
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(theme.foreground).child(f.function.clone()))
                    .child(div().flex_none().font_family(theme.mono_font_family.clone()).text_color(theme.muted_foreground).child(format!("{file}:{}", f.line)))
                    .on_click(cx.listener(move |this, _, window, cx| this.select_frame(i, window, cx)))
            }));
        v_flex().flex_1().min_h_0().child(bar).child(h_flex().flex_1().min_h_0().items_start().child(vars).child(stack)).into_any_element()
    }
}
