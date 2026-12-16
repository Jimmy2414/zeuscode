# ZeusCode 2-B.2: acompañar los worktrees de Claude Code (plan)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Mark which chat works in a Claude Code worktree (`🌳 rama`), let Juan see, merge or discard its changes, hide `.claude\worktrees` from the tree, the Map and Buscar, and always show the current branch next to ▶ in the status bar.

**Architecture:** Pure git helpers go in `zeus-git` (worktree list, merge with abort, remove). The chat model detects the worktree from tool paths and from `EnterWorktree`. The workspace wiring stores `ChatMeta.worktree` and draws the bar above the composer.

**Tech Stack:** Rust, GPUI + gpui-component, git CLI through `SystemRunner`.

**Spec:** `docs/superpowers/specs/2026-12-15-zeuscode-etapa2b2-worktrees-design.md`

## Global Constraints
- Every git or disk access runs off the UI thread.
- Every new git action has a test against a real temporary repo, like `zeus-git/tests/branches.rs`.
- Every visible string goes through `t`/`tf` (es + en). Add new keys to the smoke test.
- ZeusCode never answers a permission on Juan's behalf.
- Never merge on top of unsaved tabs; a conflict always ends with `git merge --abort`.
- Do not touch the project's `.gitignore`.
- Build and test only with `script\build.cmd` / `script\test.cmd`; clippy runs with `-D warnings`. No AI attribution in commits.

## Review Focus
1. **A merge with conflicts leaves the repo exactly as before:** the test `merge_conflict_aborts` checks that `git status` is clean after it.
2. **Discard with a running turn is impossible:** the button is disabled (code read).
3. **An old index without `worktree` still loads:** the test `old_index_without_worktree_loads`.
4. **A copy deleted outside ZeusCode:** the badge disappears when the folder opens (test `prune_missing_worktrees`).
5. **Paths with another case or slash style** (`C:/…` vs `c:\…`) are still detected: the test `detects_worktree_any_slash_case`.

---

### Task 1: zeus-git worktree helpers
**Files:** `crates/zeus-git/src/ops.rs`, `src/lib.rs`, test `crates/zeus-git/tests/worktrees.rs`
**Produces:**
- `pub struct Worktree { pub path: PathBuf, pub branch: Option<String> }`
- `pub fn parse_worktrees(porcelain: &str) -> Vec<Worktree>`
- `pub fn worktrees(r, root) -> Result<Vec<Worktree>, GitError>`
- `pub fn changed_files(r, root, branch) -> Result<Vec<String>, GitError>`: `git diff --name-only HEAD...<branch>` plus `git -C <wt> status --porcelain`
- `pub fn commit_all_in(r, wt, msg) -> Result<bool, GitError>`: `false` if there was nothing to commit
- `pub enum MergeResult { Merged, Conflicts(Vec<String>) }`
- `pub fn merge_branch(r, root, branch, msg) -> Result<MergeResult, GitError>`: `--no-ff`; on conflict, list the files (`diff --name-only --diff-filter=U`), then `merge --abort`
- `pub fn remove_worktree(r, root, wt, branch) -> Result<(), GitError>`: `worktree remove --force` + `branch -D`

- [ ] Tests:
  - `parse_porcelain` (two entries, one detached);
  - `merge_clean` (a file changed only in the branch appears in the root);
  - `merge_conflict_aborts` (same line changed in both: `Conflicts(["a.txt"])` and the root status is clean);
  - `remove_deletes_copy_and_branch`.
- [ ] Run them (FAIL), implement, run them (PASS), clippy. Commit `feat(git): worktrees, unir con abort y borrar copia`.

### Task 2: detect the worktree of a chat (pure)
**Files:** `crates/zeus-app/src/model/chats.rs`, `model/chat.rs`; tests in `tests/chats.rs` and `tests/chat.rs`
**Produces:**
- `ChatMeta.worktree: Option<String>` with `#[serde(default)]`; update the exact-keys test.
- `pub fn worktree_of(root: &Path, path: &Path) -> Option<String>`: the relative `.claude\worktrees\<nombre>`, comparing lowercase with `\`.
- `Chat::worktree_hint(&self) -> Option<PathBuf>`: the newest tool diff path or detail inside a worktree.
- `Applied.entered_worktree: bool`: an `EnterWorktree` or `ExitWorktree` tool completed. It also works during a replay.
- `pub fn prune_missing(index: &mut ChatIndex, existing: &[PathBuf])`.

- [ ] Tests: `detects_worktree_any_slash_case`, `outside_worktree_is_none`, `old_index_without_worktree_loads`, `prune_missing_worktrees`, `enter_worktree_tool_flags_applied`.
- [ ] FAIL → implement → PASS → commit `feat(chats): reconocer la copia (worktree) de cada chat`.

### Task 3: hide `.claude\worktrees` and show the branch in the status bar
**Files:** `model/files.rs` (scan), `model/search.rs` (walk; the Map uses the same `SKIP_DIRS` walk), `ui/workspace.rs` `render_status`, `ui/git_panel.rs`
- Skip the directory `.claude\worktrees` only, not all of `.claude`: add `fn skip_path(rel: &Path) -> bool` in `model/files.rs` and use it in the scan, the search and the Map.
- In the status bar, right after the run pill: `⎇ {branch}` from `self.git.read(cx).branch()`, a new `pub fn branch(&self) -> Option<String>` on GitPanel. Hidden without a repo. A click opens `LeftTab::Git`.
- [ ] Tests: `scan_hides_claude_worktrees_keeps_claude` and `search_skips_worktrees`.
- [ ] Release build, plus a screenshot with `shot.ps1` without `-Keys`. Commit `feat: rama en la barra de estado; ocultar las copias de los chats`.

### Task 4: wiring: badge, bar, Ver cambios, Unir, Descartar
**Files:** `ui/workspace/assistant_wiring.rs`, `ui/chat_list.rs`, `ui/assistant.rs`, `ui/big_diff.rs`, locales
- **In the drain:** when `worktree_hint` changes or `entered_worktree` is set, run `worktrees()` in the background and store the copy in `ChatMeta.worktree`. Save the index.
- **On folder open:** `prune_missing`.
- **List row:** the right-hand text `🌳 <rama>` when the dot is Idle or Busy.
- **Assistant header:** `Claude Code · 🌳 <rama>`.
- **Bar above the composer** (not during a turn): `AssistantPanel::set_worktree(Option<WorktreeBar { branch, files: usize, merged: bool }>)`. Its events are `AssistantEvent::{ViewWorktree, MergeWorktree, DiscardWorktree, AskChatToResolve(Vec<String>)}`.
- **Ver cambios:** add `BigDiff::read_only(..)`, with no answer buttons.
- **Unir:**
  1. Refuse if any tab is dirty, and say which.
  2. `commit_all_in` with "Chat: <título>".
  3. `merge_branch`. On `Conflicts`, the notice `wt.conflicts` plus the button "Pedírselo al chat", which fills the composer with the spec's text.
  4. On `Merged`, `reload_from_disk`, refresh Git, then "Unido ✓" and "Borrar la copia".
- **Descartar:** a confirm dialog → `remove_worktree` → `worktree = None`.
- New locale keys: `wt.working`, `wt.files`, `wt.view`, `wt.merge`, `wt.discard`, `wt.discard_confirm`, `wt.merged`, `wt.delete_copy`, `wt.conflicts`, `wt.ask_chat`, `wt.dirty_tabs`, `wt.busy`. Add them to the smoke test.
- [ ] Full suite, clippy and the release build pass.
- [ ] Manual check with the real Claude: ask a chat to "usá un worktree y cambiá X", see 🌳, Ver cambios, Unir.
- [ ] Commit `feat(2B.2): acompañar las copias (worktrees) de cada chat`.
