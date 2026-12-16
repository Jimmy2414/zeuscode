use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{Config, TermMode};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb as VteRgb};
use alacritty_terminal::Term;

use crate::{Cell, CellStyle, Rgb, Shell};

/// Lines kept above the screen for scrolling back.
const SCROLLBACK: usize = 5000;

/// Colors of the terminal: the 16 ANSI colors plus default text and background.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub ansi: [Rgb; 16],
    pub fg: Rgb,
    pub bg: Rgb,
}

impl Default for Palette {
    /// xterm's defaults.
    fn default() -> Self {
        Palette {
            ansi: [
                Rgb(0, 0, 0),
                Rgb(205, 0, 0),
                Rgb(0, 205, 0),
                Rgb(205, 205, 0),
                Rgb(0, 0, 238),
                Rgb(205, 0, 205),
                Rgb(0, 205, 205),
                Rgb(229, 229, 229),
                Rgb(127, 127, 127),
                Rgb(255, 0, 0),
                Rgb(0, 255, 0),
                Rgb(255, 255, 0),
                Rgb(92, 92, 255),
                Rgb(255, 0, 255),
                Rgb(0, 255, 255),
                Rgb(255, 255, 255),
            ],
            fg: Rgb(229, 229, 229),
            bg: Rgb(0, 0, 0),
        }
    }
}

impl Palette {
    /// Color for an index of the 256-color table (16..=255 are the cube and the grays).
    fn indexed(&self, i: u8) -> Rgb {
        match i {
            0..=15 => self.ansi[i as usize],
            16..=231 => {
                let i = i - 16;
                let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
                Rgb(level(i / 36), level((i / 6) % 6), level(i % 6))
            }
            _ => {
                let g = 8 + (i - 232) * 10;
                Rgb(g, g, g)
            }
        }
    }

    fn named(&self, n: NamedColor) -> Rgb {
        let dim = |c: Rgb| Rgb((c.0 as u16 * 2 / 3) as u8, (c.1 as u16 * 2 / 3) as u8, (c.2 as u16 * 2 / 3) as u8);
        let idx = n as usize;
        match n {
            NamedColor::Foreground | NamedColor::BrightForeground | NamedColor::Cursor => self.fg,
            NamedColor::Background => self.bg,
            NamedColor::DimForeground => dim(self.fg),
            _ if idx < 16 => self.ansi[idx],
            // DimBlack..DimWhite follow Cursor (258).
            _ => dim(self.ansi[(idx - 259).min(7)]),
        }
    }
}

/// The visible part of the terminal, copied so the UI can draw it without holding a lock.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub rows: Vec<Vec<Cell>>,
    /// (column, row) on screen.
    pub cursor: (u16, u16),
    pub cursor_visible: bool,
    pub app_cursor: bool,
    /// The program asked for bracketed paste (pasted text goes between ESC[200~ and ESC[201~).
    pub bracketed_paste: bool,
    pub title: Option<String>,
    /// Selected cells: (row on screen, columns), for the highlight.
    pub selected: Vec<(usize, std::ops::Range<usize>)>,
}

/// How a mouse selection grows: by cell (drag), by word (double click) or by line (triple click).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelKind {
    Simple,
    Word,
    Line,
}

#[derive(Default)]
struct Shared {
    dirty: AtomicBool,
    exited: AtomicBool,
    title: Mutex<Option<String>>,
    sender: Mutex<Option<EventLoopSender>>,
    palette: Mutex<Palette>,
    size: Mutex<(u16, u16)>,
}

#[derive(Clone)]
struct Listener(Arc<Shared>);

impl Listener {
    fn reply(&self, text: String) {
        if let Some(s) = self.0.sender.lock().unwrap().as_ref() {
            let _ = s.send(Msg::Input(text.into_bytes().into()));
        }
    }
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::Wakeup => self.0.dirty.store(true, Ordering::Release),
            Event::ChildExit(_) | Event::Exit => {
                self.0.exited.store(true, Ordering::Release);
                self.0.dirty.store(true, Ordering::Release);
            }
            Event::Title(t) => *self.0.title.lock().unwrap() = Some(t),
            Event::ResetTitle => *self.0.title.lock().unwrap() = None,
            // Answers to the program's questions (cursor position, colors, size): ConPTY waits for some.
            Event::PtyWrite(text) => self.reply(text),
            Event::ColorRequest(i, format) => {
                let p = *self.0.palette.lock().unwrap();
                let c = match i {
                    256 => p.fg,
                    257 => p.bg,
                    i if i < 256 => p.indexed(i as u8),
                    _ => p.fg,
                };
                self.reply(format(VteRgb { r: c.0, g: c.1, b: c.2 }));
            }
            Event::TextAreaSizeRequest(format) => {
                let (cols, rows) = *self.0.size.lock().unwrap();
                self.reply(format(window_size(cols, rows)));
            }
            _ => {}
        }
    }
}

fn window_size(cols: u16, rows: u16) -> WindowSize {
    WindowSize { num_lines: rows, num_cols: cols, cell_width: 8, cell_height: 16 }
}

/// A shell running on a Windows pseudo console. Reading and parsing happen on alacritty's own
/// thread; writes go through its channel, so no call here waits on the shell.
pub struct TerminalSession {
    term: Arc<FairMutex<Term<Listener>>>,
    shared: Arc<Shared>,
    sender: EventLoopSender,
    pid: u32,
}

impl TerminalSession {
    pub fn spawn(shell: &Shell, cwd: &Path, cols: u16, rows: u16) -> Result<TerminalSession, String> {
        let shared = Arc::new(Shared::default());
        *shared.size.lock().unwrap() = (cols, rows);
        let mut env = std::collections::HashMap::new();
        env.insert("TERM".to_string(), "xterm-256color".to_string());
        env.insert("COLORTERM".to_string(), "truecolor".to_string());
        env.insert("LANG".to_string(), "C.UTF-8".to_string());
        // Git Bash's /etc/profile would `cd ~` without this.
        env.insert("CHERE_INVOKING".to_string(), "1".to_string());
        let options = tty::Options {
            shell: Some(tty::Shell::new(shell.program.to_string_lossy().into_owned(), shell.args.clone())),
            working_directory: Some(cwd.to_path_buf()),
            drain_on_exit: false,
            env,
            #[cfg(windows)]
            escape_args: true,
        };
        let pty = tty::new(&options, window_size(cols, rows), 0).map_err(|e| e.to_string())?;
        #[cfg(windows)]
        let pid = pty.child_watcher().pid().map(|p| p.get()).unwrap_or(0);
        #[cfg(not(windows))]
        let pid = pty.child().id();
        // Not in ZeusCode's Job Object: programs the user starts here (a browser, VS Code) must
        // outlive ZeusCode. The shell itself is stopped by kill_tree when the view drops.
        let listener = Listener(shared.clone());
        let config = Config { scrolling_history: SCROLLBACK, ..Config::default() };
        let term = Term::new(config, &TermSize::new(cols as usize, rows as usize), listener.clone());
        let term = Arc::new(FairMutex::new(term));
        let event_loop = EventLoop::new(term.clone(), listener, pty, false, false).map_err(|e| e.to_string())?;
        let sender = event_loop.channel();
        *shared.sender.lock().unwrap() = Some(sender.clone());
        event_loop.spawn();
        Ok(TerminalSession { term, shared, sender, pid })
    }

    pub fn write(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            // Typing clears the selection, like any terminal.
            let mut term = self.term.lock();
            if term.selection.take().is_some() {
                self.shared.dirty.store(true, Ordering::Release);
            }
            drop(term);
            let _ = self.sender.send(Msg::Input(bytes.into()));
        }
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        let cols = cols.max(2);
        let rows = rows.max(1);
        {
            let mut size = self.shared.size.lock().unwrap();
            if *size == (cols, rows) {
                return;
            }
            *size = (cols, rows);
        }
        self.term.lock().resize(TermSize::new(cols as usize, rows as usize));
        let _ = self.sender.send(Msg::Resize(window_size(cols, rows)));
        self.shared.dirty.store(true, Ordering::Release);
    }

    /// Scrolls back (positive) or forward (negative) through the history.
    pub fn scroll(&self, lines: i32) {
        self.term.lock().scroll_display(Scroll::Delta(lines));
        self.shared.dirty.store(true, Ordering::Release);
    }

    /// A cell on screen (column, row) as a point of the grid, taking the scroll into account.
    fn grid_point(term: &Term<Listener>, col: usize, row: usize) -> Point {
        let offset = term.grid().display_offset() as i32;
        let col = col.min(term.columns().saturating_sub(1));
        let row = row.min(term.screen_lines().saturating_sub(1));
        Point::new(Line(row as i32 - offset), Column(col))
    }

    pub fn start_selection(&self, col: usize, row: usize, kind: SelKind) {
        let mut term = self.term.lock();
        let p = Self::grid_point(&term, col, row);
        let ty = match kind {
            SelKind::Simple => SelectionType::Simple,
            SelKind::Word => SelectionType::Semantic,
            SelKind::Line => SelectionType::Lines,
        };
        term.selection = Some(Selection::new(ty, p, Side::Left));
        self.shared.dirty.store(true, Ordering::Release);
    }

    pub fn update_selection(&self, col: usize, row: usize) {
        let mut term = self.term.lock();
        let p = Self::grid_point(&term, col, row);
        if let Some(sel) = term.selection.as_mut() {
            sel.update(p, Side::Right);
            self.shared.dirty.store(true, Ordering::Release);
        }
    }

    pub fn clear_selection(&self) {
        if self.term.lock().selection.take().is_some() {
            self.shared.dirty.store(true, Ordering::Release);
        }
    }

    /// The selected text, or `None` when nothing (or only blanks) is selected.
    pub fn selection_text(&self) -> Option<String> {
        self.term.lock().selection_to_string().filter(|t| !t.is_empty())
    }

    pub fn set_palette(&self, palette: Palette) {
        *self.shared.palette.lock().unwrap() = palette;
        self.shared.dirty.store(true, Ordering::Release);
    }

    /// True when there's something new to draw since the last call.
    pub fn take_dirty(&self) -> bool {
        self.shared.dirty.swap(false, Ordering::AcqRel)
    }

    pub fn exited(&self) -> bool {
        self.shared.exited.load(Ordering::Acquire)
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn snapshot(&self) -> Snapshot {
        let palette = *self.shared.palette.lock().unwrap();
        let term = self.term.lock();
        let cols = term.columns();
        let lines = term.screen_lines();
        let content = term.renderable_content();
        let offset = content.display_offset as i32;
        let resolve = |c: Color| -> Rgb {
            match c {
                Color::Spec(rgb) => Rgb(rgb.r, rgb.g, rgb.b),
                Color::Indexed(i) => content.colors[i as usize].map(|c| Rgb(c.r, c.g, c.b)).unwrap_or_else(|| palette.indexed(i)),
                Color::Named(n) => content.colors[n].map(|c| Rgb(c.r, c.g, c.b)).unwrap_or_else(|| palette.named(n)),
            }
        };
        let blank = Cell { ch: ' ', wide_spacer: false, style: CellStyle { fg: palette.fg, bg: palette.bg, ..Default::default() } };
        let mut rows = vec![vec![blank; cols]; lines];
        let sel = content.selection;
        let mut picked = vec![vec![false; cols]; lines];
        for indexed in content.display_iter {
            let row = indexed.point.line.0 + offset;
            let col = indexed.point.column.0;
            if row < 0 || row as usize >= lines || col >= cols {
                continue;
            }
            if sel.is_some_and(|r| r.contains(indexed.point)) {
                picked[row as usize][col] = true;
            }
            let cell = &indexed.cell;
            let mut fg = resolve(cell.fg);
            let bg = resolve(cell.bg);
            if cell.flags.contains(Flags::HIDDEN) {
                fg = bg;
            }
            rows[row as usize][col] = Cell {
                ch: if cell.c == '\0' || cell.c == '\t' { ' ' } else { cell.c },
                wide_spacer: cell.flags.contains(Flags::WIDE_CHAR_SPACER),
                style: CellStyle {
                    fg,
                    bg,
                    bold: cell.flags.intersects(Flags::BOLD),
                    italic: cell.flags.intersects(Flags::ITALIC),
                    underline: cell.flags.intersects(Flags::ALL_UNDERLINES),
                    inverse: cell.flags.contains(Flags::INVERSE),
                },
            };
        }
        let cursor_row = content.cursor.point.line.0 + offset;
        let mode = content.mode;
        Snapshot {
            rows,
            cursor: (content.cursor.point.column.0 as u16, cursor_row.max(0) as u16),
            cursor_visible: mode.contains(TermMode::SHOW_CURSOR) && cursor_row >= 0 && (cursor_row as usize) < lines,
            app_cursor: mode.contains(TermMode::APP_CURSOR),
            bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
            title: self.shared.title.lock().unwrap().clone(),
            selected: ranges(&picked),
        }
    }

    /// Stops the shell and everything it started.
    pub fn kill(self) {
        drop(self);
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        if self.pid != 0 && !self.exited() {
            zeus_core::kill_tree(self.pid);
        }
        let _ = self.sender.send(Msg::Shutdown);
    }
}

/// Runs of selected cells per row.
fn ranges(picked: &[Vec<bool>]) -> Vec<(usize, std::ops::Range<usize>)> {
    let mut out = Vec::new();
    for (r, row) in picked.iter().enumerate() {
        let mut start = None;
        for (c, on) in row.iter().chain(std::iter::once(&false)).enumerate() {
            match (*on, start) {
                (true, None) => start = Some(c),
                (false, Some(s0)) => {
                    out.push((r, s0..c));
                    start = None;
                }
                _ => {}
            }
        }
    }
    out
}
