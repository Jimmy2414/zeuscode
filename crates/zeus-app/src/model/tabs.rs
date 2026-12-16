use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub path: PathBuf,
    pub saved_text: String,
    pub dirty: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseResult {
    Closed,
    NeedsConfirm,
}

#[derive(Debug, Default)]
pub struct Tabs {
    tabs: Vec<Tab>,
    active: Option<usize>,
}

/// Windows paths are case-insensitive.
fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase().replace('\\', "/") == b.to_string_lossy().to_lowercase().replace('\\', "/")
}

impl Tabs {
    /// Opens a tab, or activates it if the file is already open.
    pub fn open(&mut self, path: PathBuf, text: String) -> usize {
        if let Some(i) = self.tabs.iter().position(|t| same_path(&t.path, &path)) {
            self.active = Some(i);
            return i;
        }
        self.tabs.push(Tab { path, saved_text: text, dirty: false });
        let i = self.tabs.len() - 1;
        self.active = Some(i);
        i
    }

    /// A folder moved from `from` to `to`: tabs of files inside it now point to the new place.
    pub fn rebase(&mut self, from: &Path, to: &Path) {
        for t in &mut self.tabs {
            if let Ok(rest) = t.path.strip_prefix(from) {
                t.path = to.join(rest);
            }
        }
    }

    /// Re-reads tabs without unsaved edits (a move may have rewritten their imports).
    /// Returns true when the active tab's text changed, so the editor must show it again.
    pub fn refresh_saved(&mut self, read: impl Fn(&Path) -> Option<String>) -> bool {
        let mut active_changed = false;
        for (i, t) in self.tabs.iter_mut().enumerate() {
            if t.dirty {
                continue;
            }
            if let Some(text) = read(&t.path) {
                if text != t.saved_text {
                    t.saved_text = text;
                    active_changed |= self.active == Some(i);
                }
            }
        }
        active_changed
    }

    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn active(&self) -> Option<&Tab> {
        self.active.and_then(|i| self.tabs.get(i))
    }

    pub fn active_index(&self) -> Option<usize> {
        self.active
    }

    pub fn set_active(&mut self, ix: usize) {
        if ix < self.tabs.len() {
            self.active = Some(ix);
        }
    }

    /// Updates the active tab's dirty flag from the editor's current text.
    pub fn mark_edited(&mut self, current_text: &str) {
        if let Some(t) = self.active.and_then(|i| self.tabs.get_mut(i)) {
            t.dirty = current_text != t.saved_text;
        }
    }

    pub fn save_active(
        &mut self,
        current_text: &str,
        write: impl FnOnce(&Path, &str) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        let Some(t) = self.active.and_then(|i| self.tabs.get_mut(i)) else { return Ok(()) };
        write(&t.path, current_text)?;
        t.saved_text = current_text.to_string();
        t.dirty = false;
        Ok(())
    }

    /// Saves every dirty tab with the text `text_for` gives; returns the paths that could not be saved.
    /// A tab without text, or whose write fails, stays dirty (never written as an empty file).
    pub fn save_dirty(
        &mut self,
        text_for: impl Fn(&Path) -> Option<String>,
        mut write: impl FnMut(&Path, &str) -> std::io::Result<()>,
    ) -> Vec<PathBuf> {
        let mut failed = Vec::new();
        for tab in self.tabs.iter_mut().filter(|t| t.dirty) {
            match text_for(&tab.path) {
                Some(text) if write(&tab.path, &text).is_ok() => {
                    tab.saved_text = text;
                    tab.dirty = false;
                }
                _ => failed.push(tab.path.clone()),
            }
        }
        failed
    }

    pub fn close(&mut self, ix: usize) -> CloseResult {
        match self.tabs.get(ix) {
            Some(t) if t.dirty => CloseResult::NeedsConfirm,
            Some(_) => {
                self.force_close(ix);
                CloseResult::Closed
            }
            None => CloseResult::Closed,
        }
    }

    pub fn force_close(&mut self, ix: usize) {
        if ix >= self.tabs.len() {
            return;
        }
        self.tabs.remove(ix);
        self.active = match self.active {
            _ if self.tabs.is_empty() => None,
            Some(a) if a > ix => Some(a - 1),
            Some(a) if a == ix => Some(ix.min(self.tabs.len() - 1)),
            other => other,
        };
    }

    pub fn any_dirty(&self) -> bool {
        self.tabs.iter().any(|t| t.dirty)
    }
}
