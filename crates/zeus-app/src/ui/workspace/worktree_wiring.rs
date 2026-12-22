//! 2-B.2: ZeusCode follows the copies (worktrees) Claude Code decides to work in. It never creates
//! one: it notices them (paths under `.claude\worktrees`, `EnterWorktree`), shows `🌳 rama`, and
//! lets Juan see the changes, merge them into his branch, or delete the copy.

use super::*;
use crate::model::chats::{prune_missing, worktree_of};
use crate::ui::assistant::WorktreeBar;
use crate::ui::big_diff::{BigDiff, BigDiffEvent};
use zeus_agent::types::FileDiff;
use zeus_git::{changed_files, commit_all_in, merge_base, merge_branch_open, remove_worktree, show_file, worktrees, MergeResult};

/// A chat's copy as last read from git.
#[derive(Clone, Debug)]
pub(crate) struct ChatCopy {
    pub path: PathBuf,
    pub branch: String,
    pub files: usize,
    pub merged: bool,
    pub working: bool,
}

fn runner() -> SystemRunner {
    SystemRunner::default()
}

impl Workspace {
    /// Reads `git worktree list` and each chat's changed files off the UI thread; forgets the copies
    /// that no longer exist; refreshes the list and the bar.
    pub(super) fn refresh_copies(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        let wanted: Vec<(String, String)> = self.chats.chats.iter().filter_map(|c| c.worktree.clone().map(|w| (c.id.clone(), w))).collect();
        cx.spawn_in(window, async move |this, cx| {
            let r = root.clone();
            let found = cx
                .background_executor()
                .spawn(async move {
                    let run = runner();
                    let Ok(list) = worktrees(&run, &r) else { return None };
                    let copies: Vec<(String, Option<ChatCopy>)> = wanted
                        .into_iter()
                        .map(|(id, rel)| {
                            let hit = list.iter().find(|w| worktree_of(&r, &w.path).is_some_and(|x| x.eq_ignore_ascii_case(&rel)));
                            let copy = hit.and_then(|w| {
                                let branch = w.branch.clone()?;
                                let files = changed_files(&run, &r, &w.path, &branch).map(|f| f.len()).unwrap_or(0);
                                Some(ChatCopy { path: w.path.clone(), branch, files, merged: false, working: false })
                            });
                            (id, copy)
                        })
                        .collect();
                    Some((list.into_iter().map(|w| w.path).collect::<Vec<_>>(), copies))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some((paths, copies)) = found else { return };
                if this.root.as_ref() != Some(&root) {
                    return;
                }
                let before = this.chats.clone();
                prune_missing(&mut this.chats, &root, &paths);
                if this.chats != before {
                    this.save_chats(cx);
                }
                for (id, copy) in copies {
                    match copy {
                        Some(mut c) => {
                            // A merge already done stays shown as done until the copy changes again.
                            if let Some(old) = this.chat_copies.get(&id) {
                                c.merged = old.merged && c.files == 0;
                            }
                            this.chat_copies.insert(id, c);
                        }
                        None => {
                            this.chat_copies.remove(&id);
                        }
                    }
                }
                this.sync_worktree_bar(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// After a batch of a chat's events: a path inside a copy, or `EnterWorktree`/`ExitWorktree`.
    pub(super) fn detect_copy(&mut self, id: &str, hint: Option<PathBuf>, entered: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        let current = self.chats.get(id).and_then(|c| c.worktree.clone());
        let rel = hint.as_deref().and_then(|p| worktree_of(&root, p));
        // Old messages keep pointing at a copy (even one already deleted): act only on a new hint.
        let new_hint = rel.is_some() && self.copy_hints.get(id) != rel.as_ref();
        if let Some(r) = &rel {
            self.copy_hints.insert(id.to_string(), r.clone());
        }
        if let Some(rel) = rel.filter(|_| new_hint) {
            if current.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(&rel)) && !entered {
                return;
            }
            if let Some(m) = self.chats.get_mut(id) {
                m.worktree = Some(rel);
            }
            self.save_chats(cx);
            self.refresh_copies(window, cx);
            return;
        }
        if !entered {
            return;
        }
        // EnterWorktree without a path yet: the copy nobody else claims is this chat's.
        let taken: Vec<String> = self.chats.chats.iter().filter_map(|c| c.worktree.clone()).map(|w| w.to_lowercase()).collect();
        let id = id.to_string();
        cx.spawn_in(window, async move |this, cx| {
            let r = root.clone();
            let list = cx.background_executor().spawn(async move { worktrees(&runner(), &r).unwrap_or_default() }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let still = current.as_ref().is_some_and(|c| list.iter().any(|w| worktree_of(&root, &w.path).is_some_and(|x| x.eq_ignore_ascii_case(c))));
                if !still {
                    let free = list.iter().filter_map(|w| worktree_of(&root, &w.path)).find(|w| !taken.contains(&w.to_lowercase()));
                    if let Some(m) = this.chats.get_mut(&id) {
                        m.worktree = free;
                    }
                    this.save_chats(cx);
                }
                this.refresh_copies(window, cx);
            });
        })
        .detach();
    }

    /// The bar and the header of the open chat.
    pub(super) fn sync_worktree_bar(&mut self, cx: &mut Context<Self>) {
        let bar = self.assistant_active_id.as_ref().and_then(|id| self.chat_copies.get(id)).map(|c| WorktreeBar {
            branch: c.branch.clone(),
            files: c.files,
            merged: c.merged,
            working: c.working,
        });
        self.assistant.update(cx, |p, cx| p.set_worktree(bar, cx));
    }

    /// The branch shown in the list for a chat in a copy.
    pub(super) fn copy_branch(&self, id: &str) -> Option<String> {
        self.chat_copies.get(id).map(|c| c.branch.clone())
    }

    fn active_copy(&self) -> Option<(String, ChatCopy)> {
        let id = self.assistant_active_id.clone()?;
        let c = self.chat_copies.get(&id)?.clone();
        Some((id, c))
    }

    fn set_copy_working(&mut self, id: &str, working: bool, cx: &mut Context<Self>) {
        if let Some(c) = self.chat_copies.get_mut(id) {
            c.working = working;
        }
        self.sync_worktree_bar(cx);
    }

    fn chat_notice(&mut self, id: &str, key: &'static str, msg: String, cx: &mut Context<Self>) {
        self.assistant.update(cx, |p, cx| {
            p.chat_by_id_mut(id).items.push(crate::model::chat::Item::Notice(key, msg, None));
            p.after_batch(cx);
        });
    }

    /// Ver cambios: every file the copy changed, against where it started from Juan's branch.
    pub(super) fn view_worktree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(root), Some((_, copy))) = (self.root.clone(), self.active_copy()) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let diffs = cx
                .background_executor()
                .spawn(async move {
                    let run = runner();
                    let base = merge_base(&run, &root, &copy.branch).unwrap_or_else(|_| "HEAD".into());
                    changed_files(&run, &root, &copy.path, &copy.branch)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|f| {
                            let old_text = show_file(&run, &root, &base, &f).ok().flatten();
                            let new_text = std::fs::read_to_string(copy.path.join(&f)).unwrap_or_default();
                            FileDiff { path: copy.path.join(&f), old_text, new_text }
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                let view = cx.new(|cx| BigDiff::read_only(&diffs, cx));
                this._overlay_subs.insert(
                    "big-diff",
                    cx.subscribe_in(&view, window, |this, _, _: &BigDiffEvent, window, cx| {
                        this.big_diff = None;
                        this.focus_handle.focus(window, cx);
                        cx.notify();
                    }),
                );
                view.update(cx, |v, cx| v.focus(window, cx));
                this.big_diff = Some(view);
                cx.notify();
            });
        })
        .detach();
    }

    /// Unir a mi rama: commit what is pending in the copy, then merge; conflicts stay open for the resolver.
    pub(super) fn merge_worktree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(root), Some((id, copy))) = (self.root.clone(), self.active_copy()) else { return };
        let dirty: Vec<String> = self.tabs.tabs().iter().filter(|t| t.dirty).filter_map(|t| t.path.file_name().map(|n| n.to_string_lossy().into_owned())).collect();
        if !dirty.is_empty() {
            self.chat_notice(&id, "wt.dirty_tabs", dirty.join(", "), cx);
            return;
        }
        let title = self.chats.get(&id).map(|c| c.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| t(LANG, "chats.untitled"));
        self.set_copy_working(&id, true, cx);
        cx.spawn_in(window, async move |this, cx| {
            let r = root.clone();
            let (wt, br, msg) = (copy.path.clone(), copy.branch.clone(), title.clone());
            let result = cx
                .background_executor()
                .spawn(async move {
                    let run = runner();
                    commit_all_in(&run, &wt, &format!("Chat: {msg}"))?;
                    merge_branch_open(&run, &r, &br, &format!("Unir chat: {msg}"))
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.set_copy_working(&id, false, cx);
                match result {
                    Ok(MergeResult::Merged) => {
                        if let Some(c) = this.chat_copies.get_mut(&id) {
                            c.merged = true;
                            c.files = 0;
                        }
                        this.sync_worktree_bar(cx);
                        this.git.update(cx, |g, cx| g.refresh(cx));
                        this.reload_from_disk(window, cx);
                    }
                    // The merge stays open: Git shows the conflicts and the first one opens in the resolver.
                    Ok(MergeResult::Conflicts(files)) => {
                        this.chat_notice(&id, "wt.conflicts", files.join(", "), cx);
                        this.left = LeftTab::Git;
                        this.left_open = true;
                        this.git.update(cx, |g, cx| g.refresh(cx));
                        this.reload_from_disk(window, cx);
                        if let Some(first) = files.first() {
                            this.open_conflict(first.clone(), zeus_git::MergeKind::Merge, window, cx);
                        }
                    }
                    Err(e) => this.chat_notice(&id, "wt.merge_failed", e.message(LANG), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Descartar / Borrar la copia: asks first, then deletes the copy and its branch.
    pub(super) fn ask_discard_worktree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, copy)) = self.active_copy() else { return };
        let view = cx.entity().downgrade();
        let branch = copy.branch.clone();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (view, id) = (view.clone(), id.clone());
            dialog
                .title(t(LANG, "wt.discard_title"))
                .description(tf(LANG, "wt.discard_confirm", &[("branch", &branch)]))
                .close_button(true)
                .footer(
                    h_flex()
                        .gap_2()
                        .justify_end()
                        .w_full()
                        .child(Button::new("wt-del-cancel").ghost().label(t(LANG, "dialog.cancel")).on_click(|_, window, cx| window.close_dialog(cx)))
                        .child(Button::new("wt-del-ok").danger().label(t(LANG, "wt.discard")).on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            let _ = view.update(cx, |this, cx| this.discard_worktree(&id, window, cx));
                        })),
                )
        });
    }

    fn discard_worktree(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(root), Some(copy)) = (self.root.clone(), self.chat_copies.get(id).cloned()) else { return };
        let id = id.to_string();
        self.set_copy_working(&id, true, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move { remove_worktree(&runner(), &root, &copy.path, &copy.branch) }).await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        this.chat_copies.remove(&id);
                        if let Some(m) = this.chats.get_mut(&id) {
                            m.worktree = None;
                        }
                        this.save_chats(cx);
                        this.sync_worktree_bar(cx);
                        this.git.update(cx, |g, cx| g.refresh(cx));
                    }
                    Err(e) => {
                        this.set_copy_working(&id, false, cx);
                        this.chat_notice(&id, "wt.merge_failed", e.message(LANG), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
