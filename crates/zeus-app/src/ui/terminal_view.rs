//! The Terminal tab: draws a `TerminalSession` snapshot and sends keys to the shell.

use std::ops::Range;
use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use zeus_core::{t, Lang};
use zeus_terminal::{
    copy_intent, find_shell, fit, is_text_input, key_to_bytes, paste_bytes, runs, ClipAction, Palette, Rgb, SelKind, Snapshot, TerminalSession,
};

const LANG: Lang = Lang::Es;
/// Line height relative to the font size.
const LINE_HEIGHT: f32 = 1.35;

actions!(zeus_terminal, [ToggleTerminal]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-`", ToggleTerminal, None),
        // Inside the terminal these belong to the shell (close tab / run / open folder elsewhere).
        KeyBinding::new("ctrl-w", NoAction {}, Some("Terminal")),
        KeyBinding::new("ctrl-r", NoAction {}, Some("Terminal")),
        KeyBinding::new("ctrl-o", NoAction {}, Some("Terminal")),
        // Ctrl+L clears the shell's screen; the Asistente toggle stays outside the terminal.
        KeyBinding::new("ctrl-l", NoAction {}, Some("Terminal")),
    ]);
}

/// Whether the integrated terminal is Git Bash (the Connect card's commands are bash).
pub fn terminal_is_bash() -> bool {
    find_shell(&git_dirs(), std::env::var_os("PATH").as_deref()).is_bash
}

fn git_dirs() -> Vec<PathBuf> {
    let local = zeus_core::paths::data_base();
    let mut dirs = vec![local.join("ZeusCode").join("tools").join("Git"), local.join("Programs").join("Git")];
    for var in ["ProgramFiles", "ProgramW6432"] {
        if let Ok(p) = std::env::var(var) {
            dirs.push(PathBuf::from(p).join("Git"));
        }
    }
    dirs
}

fn to_rgb(c: Hsla) -> Rgb {
    let c = Rgba::from(c);
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgb(b(c.r), b(c.g), b(c.b))
}

fn to_hsla(c: Rgb) -> Hsla {
    rgb(((c.0 as u32) << 16) | ((c.1 as u32) << 8) | c.2 as u32).into()
}

/// Terminal colors that follow the ZeusCode theme.
fn palette(cx: &App) -> Palette {
    let th = cx.theme();
    let dark = th.is_dark();
    let fg = to_rgb(th.foreground);
    let bg = to_rgb(th.background);
    let muted = to_rgb(th.muted_foreground);
    Palette {
        ansi: [
            if dark { Rgb(60, 60, 60) } else { Rgb(0, 0, 0) },
            to_rgb(th.red),
            to_rgb(th.green),
            to_rgb(th.yellow),
            to_rgb(th.blue),
            to_rgb(th.magenta),
            to_rgb(th.cyan),
            if dark { fg } else { muted },
            muted,
            to_rgb(th.red_light),
            to_rgb(th.green_light),
            to_rgb(th.yellow_light),
            to_rgb(th.blue_light),
            to_rgb(th.magenta_light),
            to_rgb(th.cyan_light),
            if dark { Rgb(255, 255, 255) } else { fg },
        ],
        fg,
        bg,
    }
}

pub struct TerminalView {
    focus: FocusHandle,
    session: Option<TerminalSession>,
    cwd: PathBuf,
    snapshot: Snapshot,
    size: (u16, u16),
    cell: (f32, f32),
    visible: bool,
    exited: bool,
    no_bash: bool,
    scroll_rest: f32,
    palette: Option<Palette>,
    /// Top-left of the text area (from the last layout), to turn mouse positions into cells.
    origin: Point<Pixels>,
    /// The left button is down and dragging extends the selection.
    selecting: bool,
    /// With Ctrl held, the link under the mouse: (row on screen, columns), drawn underlined.
    hover_link: Option<(usize, Range<usize>)>,
}

impl TerminalView {
    pub fn new(cwd: PathBuf, cx: &mut Context<Self>) -> Self {
        // Repaint at most ~60 times a second, and only while the tab is on screen.
        cx.spawn(async move |this, cx| loop {
            let visible = this.update(cx, |this, cx| this.poll(cx)).unwrap_or(None);
            let Some(visible) = visible else { break };
            let wait = if visible { 16 } else { 250 };
            cx.background_executor().timer(Duration::from_millis(wait)).await;
        })
        .detach();
        TerminalView {
            focus: cx.focus_handle(),
            session: None,
            cwd,
            snapshot: Snapshot::default(),
            size: (80, 24),
            cell: (8.0, 18.0),
            visible: false,
            exited: false,
            no_bash: false,
            scroll_rest: 0.0,
            palette: None,
            origin: Point::default(),
            selecting: false,
            hover_link: None,
        }
    }

    /// `Some(visible)` while the view lives.
    fn poll(&mut self, cx: &mut Context<Self>) -> Option<bool> {
        if !self.visible {
            return Some(false);
        }
        if let Some(s) = &self.session {
            if s.take_dirty() {
                self.snapshot = s.snapshot();
                if s.exited() && !self.exited {
                    self.exited = true;
                }
                cx.notify();
            }
        }
        Some(true)
    }

    pub fn set_cwd(&mut self, cwd: PathBuf) {
        self.cwd = cwd;
    }

    pub fn pid(&self) -> Option<u32> {
        self.session.as_ref().filter(|s| !s.exited()).map(|s| s.pid())
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// Shows the tab; the shell starts the first time.
    pub fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.visible = true;
        if self.session.is_none() {
            self.start(cx);
        }
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Types `line` and Enter in this terminal (starting the shell if needed), so the user sees the real command run.
    pub fn run_line(&mut self, line: &str, cx: &mut Context<Self>) {
        if self.session.is_none() || self.exited {
            self.session = None;
            self.start(cx);
        }
        // Ctrl+U first: drop anything half-typed so only the command runs.
        self.send(format!("\x15{line}\r").into_bytes());
        cx.notify();
    }

    /// Types `text` at the prompt (after Ctrl+U clears the line) without Enter: the user runs it.
    pub fn type_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.session.is_none() || self.exited {
            self.session = None;
            self.start(cx);
        }
        self.send(format!("\x15{text}").into_bytes());
        cx.notify();
    }

    pub fn hide(&mut self) {
        self.visible = false;
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let shell = find_shell(&git_dirs(), std::env::var_os("PATH").as_deref());
        self.no_bash = !shell.is_bash;
        let cwd = if self.cwd.is_dir() { self.cwd.clone() } else { std::env::temp_dir() };
        match TerminalSession::spawn(&shell, &cwd, self.size.0, self.size.1) {
            Ok(s) => {
                let p = palette(cx);
                s.set_palette(p);
                self.palette = Some(p);
                self.session = Some(s);
                self.exited = false;
            }
            Err(e) => {
                self.exited = true;
                self.snapshot = Snapshot::default();
                eprintln!("terminal: {e}");
            }
        }
    }

    /// Stops the shell and everything started from it.
    pub fn kill(&mut self) {
        self.session = None;
        self.exited = true;
        self.snapshot = Snapshot::default();
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = k.modifiers;
        if self.exited {
            if k.key == "enter" {
                self.session = None;
                self.start(cx);
                self.focus.focus(window, cx);
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }
        if self.session.is_none() {
            return;
        }
        // Ask the live terminal (the snapshot can be a frame old): plain Ctrl+C copies only real text,
        // otherwise it stays ^C and stops the program.
        let has_selection = m.control && !m.shift && k.key == "c" && self.session.as_ref().is_some_and(|s| s.selection_text().is_some());
        match copy_intent(m.control && !m.alt, m.shift, &k.key, has_selection) {
            Some(ClipAction::Copy) => {
                self.copy(cx);
                cx.stop_propagation();
                return;
            }
            Some(ClipAction::Paste) => {
                self.paste(cx);
                cx.stop_propagation();
                return;
            }
            None => {}
        }
        if m.platform {
            return;
        }
        // Plain text (ñ, á from dead keys, emoji, IME) arrives through the input handler below.
        if is_text_input(m.control, m.alt, k.key_char.as_deref()) {
            return;
        }
        if let Some(bytes) = key_to_bytes(&k.key, m.control, m.alt, m.shift, k.key_char.as_deref(), self.snapshot.app_cursor) {
            self.send(bytes);
            cx.stop_propagation();
        }
    }

    /// Copies the selection (or, with nothing selected, the visible screen) and clears the selection.
    fn copy(&mut self, cx: &mut Context<Self>) {
        let Some(session) = &self.session else { return };
        let text = session.selection_text().unwrap_or_else(|| {
            let rows: Vec<String> = self.snapshot.rows.iter().map(|r| runs(r).0.trim_end().to_string()).collect();
            rows.join("\n").trim_end().to_string()
        });
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        session.clear_selection();
        cx.notify();
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) else { return };
        self.send(paste_bytes(&text, self.snapshot.bracketed_paste));
    }

    /// Mouse position → (column, row) on screen.
    fn cell_at(&self, pos: Point<Pixels>) -> (usize, usize) {
        let x = (f32::from(pos.x - self.origin.x) / self.cell.0).floor().max(0.0) as usize;
        let y = (f32::from(pos.y - self.origin.y) / self.cell.1).floor().max(0.0) as usize;
        (x.min(self.size.0.saturating_sub(1) as usize), y.min(self.size.1.saturating_sub(1) as usize))
    }

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        // Ctrl+click on a link (the `http://localhost:3000` a dev server prints) opens it.
        if ev.modifiers.control {
            let (c, r) = self.cell_at(ev.position);
            if let Some(row) = self.snapshot.rows.get(r) {
                let text: String = row.iter().map(|cell| cell.ch).collect();
                if let Some(url) = crate::model::links::url_at(&text, c) {
                    cx.open_url(&url);
                    return;
                }
            }
        }
        if let Some(session) = &self.session {
            let (c, r) = self.cell_at(ev.position);
            let kind = match ev.click_count {
                0 | 1 => SelKind::Simple,
                2 => SelKind::Word,
                _ => SelKind::Line,
            };
            session.start_selection(c, r, kind);
            self.selecting = true;
        }
        cx.notify();
    }

    fn on_mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        // Ctrl held over a link: underline it, so it is clear that Ctrl+click opens it.
        let link = if ev.modifiers.control && ev.pressed_button.is_none() {
            let (c, r) = self.cell_at(ev.position);
            self.snapshot.rows.get(r).and_then(|row| {
                let text: String = row.iter().map(|cell| cell.ch).collect();
                crate::model::links::link_at(&text, c).map(|(cols, _)| (r, cols))
            })
        } else {
            None
        };
        if link != self.hover_link {
            self.hover_link = link;
            cx.notify();
        }
        if !self.selecting || ev.pressed_button != Some(MouseButton::Left) {
            self.selecting = false;
            return;
        }
        if let Some(session) = &self.session {
            let (c, r) = self.cell_at(ev.position);
            session.update_selection(c, r);
            cx.notify();
        }
    }

    /// Typing jumps back to the bottom, like any terminal.
    fn send(&mut self, bytes: Vec<u8>) {
        let Some(session) = &self.session else { return };
        if self.scroll_rest != 0.0 || self.scrolled_back() {
            session.scroll(i32::MIN / 2);
            self.scroll_rest = 0.0;
        }
        session.write(bytes);
    }

    fn cursor_bounds(&self, origin: Point<Pixels>) -> Bounds<Pixels> {
        let (c, r) = self.snapshot.cursor;
        Bounds::new(
            point(origin.x + px(c as f32 * self.cell.0), origin.y + px(r as f32 * self.cell.1)),
            size(px(self.cell.0), px(self.cell.1)),
        )
    }

    fn scrolled_back(&self) -> bool {
        // The cursor leaves the screen when the view is scrolled up.
        !self.snapshot.cursor_visible && !self.snapshot.rows.is_empty()
    }

    fn on_wheel(&mut self, ev: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = &self.session else { return };
        let dy = ev.delta.pixel_delta(px(self.cell.1)).y;
        self.scroll_rest += f32::from(dy) / self.cell.1;
        let lines = self.scroll_rest.trunc() as i32;
        if lines != 0 {
            self.scroll_rest -= lines as f32;
            session.scroll(lines);
        }
        cx.stop_propagation();
    }

    fn layout(&mut self, bounds: Bounds<Pixels>) {
        self.origin = bounds.origin;
        let (cols, rows) = fit(f32::from(bounds.size.width), f32::from(bounds.size.height), self.cell.0, self.cell.1);
        if (cols, rows) != self.size {
            self.size = (cols, rows);
            if let Some(s) = &self.session {
                s.resize(cols, rows);
            }
        }
    }
}

impl Focusable for TerminalView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let font_family = cx.theme().mono_font_family.clone();
        let font_size = cx.theme().mono_font_size;
        let font_id = window.text_system().resolve_font(&font(font_family.clone()));
        let cell_w = window.text_system().advance(font_id, font_size, 'm').map(|s| f32::from(s.width)).unwrap_or(8.0);
        let line_h = f32::from(font_size) * LINE_HEIGHT;
        self.cell = (cell_w.max(1.0), line_h.max(1.0));

        let p = palette(cx);
        if self.palette != Some(p) {
            if let Some(s) = &self.session {
                s.set_palette(p);
                self.snapshot = s.snapshot();
            }
            self.palette = Some(p);
        }
        let focused = self.focus.is_focused(window);
        let (cx_col, cx_row) = self.snapshot.cursor;
        let show_cursor = self.snapshot.cursor_visible && !self.exited;
        let rows: Vec<AnyElement> = self
            .snapshot
            .rows
            .iter()
            .enumerate()
            .map(|(r, row)| {
                let mut row = row.clone();
                for (c, cell) in row.iter_mut().enumerate() {
                    let at_cursor = show_cursor && focused && r == cx_row as usize && c == cx_col as usize;
                    let selected = self.snapshot.selected.iter().any(|(sr, cols)| *sr == r && cols.contains(&c));
                    if self.hover_link.as_ref().is_some_and(|(lr, cols)| *lr == r && cols.contains(&c)) {
                        cell.style.underline = true;
                    }
                    if cell.style.inverse != (at_cursor != selected) {
                        std::mem::swap(&mut cell.style.fg, &mut cell.style.bg);
                    }
                }
                let (text, styles) = runs(&row);
                let highlights = styles
                    .into_iter()
                    .map(|(range, s)| {
                        let style = HighlightStyle {
                            color: Some(to_hsla(s.fg)),
                            background_color: (s.bg != p.bg).then(|| to_hsla(s.bg)),
                            font_weight: s.bold.then_some(FontWeight::BOLD),
                            font_style: s.italic.then_some(FontStyle::Italic),
                            underline: s.underline.then(|| UnderlineStyle { thickness: px(1.), ..Default::default() }),
                            ..Default::default()
                        };
                        (range, style)
                    })
                    .collect::<Vec<_>>();
                div()
                    .h(px(line_h))
                    .whitespace_nowrap()
                    .child(StyledText::new(text).with_highlights(highlights))
                    .into_any_element()
            })
            .collect();

        let view = cx.entity();
        let menu_view = view.clone();
        let focus = self.focus.clone();
        let message = if self.exited {
            Some(t(LANG, "terminal.exited"))
        } else if self.no_bash {
            Some(t(LANG, "terminal.no_bash"))
        } else {
            None
        };
        div()
            .id("terminal")
            .key_context("Terminal")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .font_family(font_family)
            .text_size(font_size)
            .line_height(px(line_h))
            .px_1()
            .on_key_down(cx.listener(Self::on_key))
            .on_scroll(cx.listener(Self::on_wheel))
            .when(self.hover_link.is_some(), |d| d.cursor_pointer())
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.selecting = false))
            .child(
                canvas(
                    {
                        let view = view.clone();
                        move |bounds, _, cx| view.update(cx, |this, _| this.layout(bounds))
                    },
                    move |bounds, _, window, cx| {
                        window.handle_input(&focus, ElementInputHandler::new(bounds, view.clone()), cx);
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(v_stack(rows))
            .when_some(message, |this, m| {
                this.child(div().absolute().bottom_1().right_2().text_color(cx.theme().muted_foreground).child(m))
            })
            .context_menu({
                let copy_view = menu_view.clone();
                let paste_view = menu_view;
                move |menu, _, _| {
                    let c = copy_view.clone();
                    let p = paste_view.clone();
                    menu.item(PopupMenuItem::new(t(LANG, "terminal.copy")).on_click(move |_, _, cx| c.update(cx, |this, cx| this.copy(cx))))
                        .item(PopupMenuItem::new(t(LANG, "terminal.paste")).on_click(move |_, _, cx| p.update(cx, |this, cx| this.paste(cx))))
                }
            })
    }
}

fn v_stack(children: Vec<AnyElement>) -> Div {
    div().flex().flex_col().children(children)
}

impl EntityInputHandler for TerminalView {
    fn text_for_range(&mut self, _: Range<usize>, _: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        None
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: 0..0, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        None
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: &mut Window, _: &mut Context<Self>) {
        if !self.exited && !text.is_empty() {
            self.send(text.replace("\r\n", "\r").replace('\n', "\r").into_bytes());
        }
    }

    /// IME composition in progress: the shell only gets the final text.
    fn replace_and_mark_text_in_range(&mut self, _: Option<Range<usize>>, _: &str, _: Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) {}

    fn bounds_for_range(&mut self, _: Range<usize>, element_bounds: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        Some(self.cursor_bounds(element_bounds.origin))
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}
