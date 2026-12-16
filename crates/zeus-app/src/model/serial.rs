use std::collections::VecDeque;

pub const BAUD_RATES: [u32; 6] = [9600, 19200, 38400, 57600, 115200, 250000];
pub const DEFAULT_BAUD: u32 = 9600;

/// Lines received from the board, keeping at most `max_lines`.
#[derive(Debug)]
pub struct SerialBuffer {
    lines: VecDeque<String>,
    partial: String,
    max_lines: usize,
}

impl SerialBuffer {
    pub fn new(max_lines: usize) -> Self {
        Self { lines: VecDeque::new(), partial: String::new(), max_lines: max_lines.max(1) }
    }

    pub fn push_bytes(&mut self, bytes: &[u8]) {
        self.partial.push_str(&String::from_utf8_lossy(bytes));
        while let Some(i) = self.partial.find('\n') {
            let line: String = self.partial[..i].trim_end_matches('\r').to_string();
            self.partial.drain(..=i);
            self.lines.push_back(line);
            if self.lines.len() > self.max_lines {
                self.lines.pop_front();
            }
        }
    }

    pub fn lines(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().map(String::as_str)
    }

    pub fn partial(&self) -> &str {
        &self.partial
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.partial.clear();
    }
}

impl Default for SerialBuffer {
    fn default() -> Self {
        Self::new(2000)
    }
}

/// The serial monitor holds the port: it must be closed for an upload and reopened after.
#[derive(Debug, Default)]
pub struct MonitorCoordinator {
    open_port: Option<String>,
    reopen: Option<String>,
}

impl MonitorCoordinator {
    pub fn opened(&mut self, port: &str) {
        self.open_port = Some(port.to_string());
    }

    pub fn closed(&mut self) {
        self.open_port = None;
    }

    pub fn open_port(&self) -> Option<&str> {
        self.open_port.as_deref()
    }

    /// True when the monitor holds `port` and must be closed now; it is remembered for reopening.
    pub fn before_upload(&mut self, port: &str) -> bool {
        if self.open_port.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(port)) {
            self.reopen = self.open_port.take();
            return true;
        }
        false
    }

    /// The port to reopen after the upload, if the monitor was closed for it.
    pub fn after_upload(&mut self) -> Option<String> {
        self.reopen.take()
    }
}
