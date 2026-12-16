# ZeusCode 2-B — several chats, the "💬 Chats" list and history

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Several chats per project, listed under "💬 Chats" on the left with a state dot. They survive a restart: reopening one replays its history through ACP `session/load`. Working chats run in the background, and a big diff view opens from the permission card.

**Why:** Juan asked for the chat history ("y el historial de chats tamb") and to continue with 2-B. The product page shows the chat list.

**Spec:** `docs/superpowers/specs/2026-12-15-zeuscode-etapa2b-chats-design.md` (Spanish). Its §7 lists the decisions Juan still has to confirm; do not start Task 6 before he answers §9 Q3 (the process limit).

**Verified facts (do not re-research):**
- The pinned adapter `@zed-industries/claude-agent-acp@0.23.1` advertises `loadSession: true`.
  - `session/load` replays the whole history as `session/update` notifications (`user_message_chunk`, `agent_message_chunk`, `tool_call`, `tool_call_update`) **before** it responds, then sends `available_commands_update`.
  - It reads Claude Code's own files through the official SDK. ZeusCode never reads `~/.claude`.
- Crate `agent-client-protocol` 5.9 (schema 1.25) has `LoadSessionRequest` without a feature gate. Do **not** enable `unstable_*` features; resume, fork and list are not used.
- `map_update` currently drops `SessionUpdate::UserMessageChunk`.

**Architecture:**
- **`zeus-agent`:** a session start mode (new or load), plus three events: `SessionStarted(id)`, `UserText`, `LoadFailed`. Still one process = one session.
- **`model/chats.rs` (new, pure):** the per-project chat index in JSON.
- **`model/sessions.rs` (new, pure):** which chats keep a process (limit 3, idle 10 min).
- **`model/chat.rs`:** a replay mode and the state dot.
- **UI:**
  - `ui/chat_list.rs` (new) is the list, drawn inside the left panel.
  - `ui/assistant.rs` shows the active chat.
  - `ui/big_diff.rs` (new) is the center diff view.
- **Wiring:** `ui/workspace/assistant_wiring.rs` replaces the single `agent` with a map of live chats.

**Base:** branch `plan-2b-chats`, from `main` 4605fe5.

## Global Constraints
- **Parallel work on `main`.** The "small plan" (zoom, a Map that keeps what was open, branches in the Git panel) changes `ui/workspace.rs` (`toggle_map`, editor zoom, settings), `ui/map_view.rs`, `ui/git_panel.rs` and possibly the Git part of `ui/workspace/shell.rs`.
  - **Start every task with `git merge main`** and resolve conflicts before writing code.
  - The integration points this plan owns:
    - `enum LeftTab` in `ui/workspace.rs` (add `Chats`, first);
    - `render_left` in `ui/workspace/shell.rs` (its tab row and section title);
    - the agent fields of `struct Workspace` (`agent`, `agent_rx`, `replies`, `agent_gen`, `agent_starting`);
    - the center `match` in `Workspace::render` (add the big diff).
  - Touch nothing else in those files.
- **Never read files in `~/.claude`.** Never store conversation text, attachments or tool output on disk; only the index of §5.3 of the spec (H-10).
- **Official tools only.** Use the pinned adapter, and the ACP methods `initialize`, `session/new`, `session/load`, `session/set_mode`, `session/prompt` and `session/cancel`.
- **The safety rules of 2-A stay.**
  - Mode `default` is forced.
  - Aceptar only sends `allow_once`.
  - Rechazar is the default and Esc.
  - A replayed tool call never asks for or answers a permission.
- **Look:** the page tokens and styles of `docs/superpowers/plans/2026-12-14-zeuscode-plan-ui-como-la-pagina.md` (Global Constraints).
  - Reuse `underline_tab` (shell.rs) and the active-item style (list_active + 2 px yellow left border).
  - Colors come from `cx.theme()`; the only fixed hex values are the tints listed there.
- **Every visible string goes through `t`/`tf`.** New keys go at the end of `crates/zeus-core/locales/{es,en}.toml`; add them to the smoke test `ai_keys_exist_in_both_languages`.
- **Never block the UI thread.** Index writes and process starts run in the background executor.
- **Build and test only with `script\build.cmd` / `script\test.cmd`.** Clippy runs with `-D warnings`.
- **Screenshots** use `script\shot.ps1 -Out <scratch>\x.png -Folder <project>`. Do **not** use `-Keys` (it steals Juan's focus, H-84) unless the report says so.
- No AI attribution in commits.

## Review Focus
1. **Replay does not act.** Replayed `tool_call` / `tool_call_update` events never reload tabs, never mark "permitido por tu configuración", never create permission cards and never push notices. → Task 3 test `replay_has_no_side_effects`.
2. **A permission in a background chat is never lost or auto-answered.** The chat's dot turns "needs you", a notification shows, and the `PermissionReply` is stored under that chat. → Task 6 code read, plus Task 3 test `waiting_permission_dot`.
3. **The index never holds conversation text.** It is a round trip of exactly the fields in the spec. A broken file becomes `.bak` and the list starts empty. → Task 2 tests `index_round_trip_has_only_metadata` and `broken_index_is_backed_up`.
4. **The process limit and idle close never kill a working chat.** A chat that is busy or waiting for a permission is never evicted. → Task 4 tests.
5. **Switching chats keeps each composer's unsent text** and the per-chat scroll. → Task 5 code read and manual check.
6. **Folder change or quit stops every live chat** off the UI thread (no orphan `node`/`claude`). → Task 6 code read and a usage-panel check.

---

### Task 1: zeus-agent: start a session new or loaded; replayed user text

**Files:**
- Modify: `crates/zeus-agent/src/client.rs`, `src/handle.rs`, `src/types.rs`, `src/bin/zeus-fake-acp.rs`.
- Tests: `crates/zeus-agent/tests/session.rs`, `tests/lifecycle.rs`, `tests/real_adapter.rs`.

**Interfaces (Produces):**
```rust
// types.rs
pub enum SessionStart { New, Load(String /* session id */) }
AgentEvent::SessionStarted(String)   // right after session/new or session/load succeeds, before Ready
AgentEvent::UserText(String)         // SessionUpdate::UserMessageChunk (text blocks only)
AgentEvent::LoadFailed(String)       // session/load answered an error; the process is then shut down
// handle.rs
pub fn start(cmd: Command, start: SessionStart) -> io::Result<(AgentHandle, Receiver<AgentEvent>)>;
```
- Handshake:
  - `initialize`;
  - then `session/new` or `session/load {sessionId, cwd, mcpServers: []}`;
  - then `SessionStarted`, `session/set_mode "default"` and `Ready`.
- Events that arrive during the load (the replay) are forwarded as usual.
- Keep `auth_required` → `NeedsLogin` for both paths.
- `LoadFailed` replaces `Died` only for a load error. The `error_text` of the error is the payload.
- Update the existing callers (`assistant_wiring.rs` and the tests) to pass `SessionStart::New`. This keeps behaviour identical.

- [ ] **Step 1: Failing tests.**
  - Fake scenario `load`: on `session/load` it sends `user_message_chunk "hola"`, `agent_message_chunk "chau"`, and a `tool_call` with status completed (kind edit, with a diff). Then it responds `{}`.
  - Fake scenario `load_missing`: `session/load` answers error `-32603` with data `"Session not found"`.
  - Test `load_replays_then_ready`: the events come in the order `UserText("hola")`, `Text("chau")`, `ToolCall(..)`, `SessionStarted(id)`, `Ready`. `SessionStarted` comes after the replay because the adapter responds after it.
  - Test `new_session_reports_its_id`: `SessionStarted` comes before `Ready`.
  - Test `load_missing_reports_load_failed`: `LoadFailed("Session not found")`, then no `Ready`, and the process is gone.
- [ ] **Step 2:** Run them; they FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** All `-p zeus-agent` tests and clippy pass.
  - Then **one** real-adapter run, extending `real_adapter.rs`: start new, send "decí ok", read `SessionStarted(id)`, shut down, then start `Load(id)` and see the `UserText` of the first prompt come back.
  - Command: `cmd //c "script\\build.cmd test --release -p zeus-agent --test real_adapter -- --ignored --nocapture"`.
- [ ] **Step 5: Commit.** `feat(agent): abrir una sesión nueva o retomarla con session/load`

### Task 2: the chat index (pure)

**Files:** Create `crates/zeus-app/src/model/chats.rs` (add it to `model/mod.rs`), and `crates/zeus-app/tests/chats.rs`.

**Interfaces (Produces):**
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentKind { Claude, Codex }
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMeta { pub id: String, pub session_id: Option<String>, pub agent: AgentKind, pub title: String, pub created: u64, pub updated: u64 }
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatIndex { pub version: u32, pub project: String, pub last_open: Option<String>, pub chats: Vec<ChatMeta> }

pub fn index_path(dir: &Path, project: &Path) -> PathBuf;   // <dir>\chats\<hash>.json; hash of the lowercased path with '\' separators
pub fn title_from(first_message: &str) -> String;           // first line, trimmed, ≤ 40 chars on a char boundary, "…" when cut; empty → "Chat nuevo" key handled by the UI
impl ChatIndex {
    pub fn load(dir: &Path, project: &Path) -> ChatIndex;   // missing → empty; broken → rename to .bak, empty
    pub fn save(&self, dir: &Path, project: &Path) -> io::Result<()>; // temp file + rename
    pub fn create(&mut self, agent: AgentKind, now: u64) -> String; // new id, newest first
    pub fn rename(&mut self, id: &str, title: &str);
    pub fn remove(&mut self, id: &str);
    pub fn touch(&mut self, id: &str, now: u64);            // updated = now, moves it to the top
}
```
- Ids are a random 128-bit hex string, from `getrandom` or the time plus a counter. Do not add a uuid crate if the workspace has none.
- `settings_dir()` is the `dir` used in production.

- [ ] **Step 1: Failing tests.**
  - `index_round_trip_has_only_metadata`: serialize, check the JSON keys are exactly the spec's, and parse it back equal.
  - `broken_index_is_backed_up`: write `{not json`, `load` gives an empty index, and `<hash>.json.bak` exists.
  - `hash_is_stable_for_case_and_slashes`: `C:\Users\A\proj` and `c:/users/a/proj` give the same path.
  - `title_is_first_line_cut_at_40`: includes a multi-byte case (`"ñ"` × 50).
  - `touch_moves_to_top` and `remove_clears_last_open`.
- [ ] **Step 2:** Run them; they FAIL. **Step 3:** Implement. **Step 4:** Tests and clippy pass.
- [ ] **Step 5: Commit.** `feat(chats): índice de chats por proyecto, sin guardar conversaciones`

### Task 3: chat model: replay mode and the state dot

**Files:** `crates/zeus-app/src/model/chat.rs`, `crates/zeus-app/tests/chat.rs`.

**Interfaces:**
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatDot { Idle, Busy, NeedsYou, Done, Error }
impl Chat {
    pub fn begin_replay(&mut self);      // phase Connecting; replaying = true
    pub fn end_replay(&mut self);        // called on Ready after a load; replaying = false
    pub fn dot(&self) -> ChatDot;        // Error if Dead; NeedsYou if any Waiting card; Busy if Busy/Connecting-with-items; Done if unseen; else Idle
    pub fn mark_seen(&mut self);         // the user is looking at it
    pub fn load_failed(&mut self, why: &str); // phase Dead, notice "ai.chat_load_failed"
}
```
- `AgentEvent::UserText(t)` appends to the last `Item::User` or starts one. Outside replay it is ignored, because the user's own bubble is already added by `user_sent`.
- While `replaying`:
  - `ToolCall` and `ToolUpdate` still build rows (status as sent);
  - `Applied` stays default: no `completed_edit`, no `reply`;
  - `auto_allowed` stays false;
  - `TurnEnded`, `Died` and `Commands` apply as usual.
- `unseen` becomes true when a turn ends (`TurnEnded`) while the chat is not marked seen. `mark_seen` clears it. The view calls it for the active chat.
- `AgentEvent::SessionStarted` and `LoadFailed` are handled by the wiring. `apply` ignores `SessionStarted`; `LoadFailed` calls `load_failed`.

- [ ] **Step 1: Failing tests.**
  - `replay_builds_history`: UserText "hola", Text "chau" and a completed edit ToolCall give `[User, Assistant, Tool]`.
  - `replay_has_no_side_effects`: the `Applied` of the completed edit has no `completed_edit`, and `auto_allowed` is false.
  - `user_text_outside_replay_is_ignored`.
  - `waiting_permission_dot` (NeedsYou), `busy_dot`, `done_until_seen`, `dead_dot_is_error`.
  - `load_failed_shows_notice`.
- [ ] **Step 2:** Run them; they FAIL. **Step 3:** Implement and add the locale key `ai.chat_load_failed` ("Esta conversación ya no está en Claude Code"). **Step 4:** Tests and clippy pass.
- [ ] **Step 5: Commit.** `feat(chat): historial retomado sin efectos y estado de cada chat`

### Task 4: which chats keep a process (pure)

**Files:** Create `crates/zeus-app/src/model/sessions.rs`, and `crates/zeus-app/tests/sessions.rs`.

**Interfaces:**
```rust
pub const MAX_LIVE: usize = 3;
pub const IDLE_CLOSE_SECS: u64 = 600;
pub struct LiveInfo { pub id: String, pub dot: ChatDot, pub last_activity: u64 }
/// Live chats to stop now because they were quiet for IDLE_CLOSE_SECS (never Busy or NeedsYou).
pub fn idle_to_close(live: &[LiveInfo], now: u64) -> Vec<String>;
/// To start `wanted` with `live` already running: Ok(None) = room; Ok(Some(id)) = stop that quiet one first;
/// Err(()) = every live chat is Busy or NeedsYou (do not start; the panel says why).
pub fn make_room(live: &[LiveInfo], wanted: &str) -> Result<Option<String>, ()>;
```
- [ ] **Step 1: Failing tests.**
  - `idle_closes_only_quiet_chats`: Busy and NeedsYou are never in the list, even after 1 h.
  - `room_when_under_limit`.
  - `evicts_the_oldest_quiet_one`.
  - `no_room_when_all_working`.
  - `wanted_already_live_needs_nothing`.
- [ ] **Step 2:** Run them; they FAIL. **Step 3:** Implement. **Step 4:** Tests and clippy pass.
- [ ] **Step 5: Commit.** `feat(chats): límite de chats con proceso y cierre de los quietos`

### Task 5: UI: the "💬 Chats" list and the panel per chat

**Files:**
- Create `crates/zeus-app/src/ui/chat_list.rs` (add it to `ui/mod.rs`).
- Modify `ui/assistant.rs`, `ui/workspace/shell.rs` (`render_left` only) and `ui/workspace.rs` (`enum LeftTab` only).
- Locales.

**Interfaces:**
```rust
// chat_list.rs — a stateless renderer the workspace calls from render_left
pub struct ChatRow { pub id: String, pub title: String, pub dot: ChatDot, pub agent: AgentKind, pub active: bool }
pub enum ChatListEvent { Open(String), New, Rename(String), Delete(String) }
pub fn render_chat_list(rows: &[ChatRow], cx: &mut Context<Workspace>) -> AnyElement; // emits via Workspace methods
pub fn dot_label(dot: ChatDot, agent: AgentKind) -> String; // right-hand text: "Claude" / "te necesita" / "listo" / "se cortó"
// assistant.rs
pub fn show_chat(&mut self, id: &str, title: &str, window: &mut Window, cx: &mut Context<Self>); // saves the current composer text and scroll under the old id, restores the new one's
```
- **`LeftTab::Chats`** is first in the header (`💬 {t("chats.title")}`), with a small yellow badge counting the chats that are `NeedsYou`.
- **Section title:** "💬 CHATS", with **＋ Nuevo** on the right, as a ghost link like "🌳 Mapa".
- **Row** (spec §5.1):
  - a 7 px dot;
  - the title, ellipsized;
  - `dot_label` in `--dim` 11 px on the right;
  - the active style when it is the open chat;
  - the Busy dot pulses with an opacity animation (gpui `with_animation`; if it is not available, use a plain yellow dot and note it in the report).
- **Right click** opens a menu with Renombrar (an inline text field) and Borrar (`ask` dialog).
- **The Assistant header** shows the chat title; "Claude Code" becomes the small agent text.
- Where the chat model lives is decided here: `AssistantPanel` keeps a `HashMap<String, Chat>` and an `active: Option<String>`, and `chat()` / `chat_mut()` return the active chat. Add `chat_by_id_mut(id)` for the wiring.

- [ ] **Step 1: Failing tests.** `dot_label` cases. A smoke test that the new keys exist in both languages: `chats.title`, `chats.new`, `chats.untitled`, `chats.rename`, `chats.delete`, `chats.delete_confirm`, `chats.needs_you`, `chats.done`, `chats.cut`, `chats.loading`, `chats.no_room`, `ai.chat_load_failed`, `chats.start_again`.
- [ ] **Step 2:** Run them; they FAIL. **Step 3:** Implement.
- [ ] **Step 4:** Tests, clippy and the release build pass. Take a screenshot with `shot.ps1` on a project and compare the list with the page's `💬 Chats` block.
- [ ] **Step 5: Commit.** `feat(ui): lista de chats a la izquierda, como en la página`

### Task 6: wiring: several live chats, history and the index

**Files:** `crates/zeus-app/src/ui/workspace/assistant_wiring.rs`, and in `ui/workspace.rs` only the agent fields of `struct Workspace` and their initialization.

Behavior:
- **Fields:**
  - Replace `agent`, `agent_rx`, `replies`, `agent_gen` and `agent_starting` with `live: HashMap<String, LiveChat>`, where `LiveChat { handle, rx, gen, replies: HashMap<String, PermissionReply>, starting: bool, last_activity: u64 }`;
  - plus `chats: ChatIndex` and `chat_gen: u64`.
- **Opening a folder** loads the index in the background and selects `last_open`. Nothing starts until the user sends a message or opens a chat that has a `session_id`.
- **Send** (on the active chat):
  - with no live process: `make_room`. On `Err`, push the notice `chats.no_room` and keep the text. On `Some(id)`, stop that one in the background.
  - Then start with `SessionStart::New` (or `Load(id)` if it has a `session_id`) and send the prompt once `Ready` comes.
  - The first message also sets the title (`title_from`), unless the user renamed it.
- **Open a chat** (click in the list):
  - `assistant.show_chat`;
  - if it has a `session_id` and no process: `begin_replay` + start with `Load`. The panel shows `chats.loading` until `Ready`, which calls `end_replay`.
- **`SessionStarted(id)`:** store it in the index (`session_id`), `touch` the chat, save in the background.
- **`LoadFailed`:** `chat.load_failed`. The notice offers `chats.start_again` (new session, same title) and Borrar.
- **Drain:**
  - one timer loop drains every `live` entry, applies each event to `assistant.chat_by_id_mut(id)` and stores permission replies under that chat;
  - `completed_edit` reloads tabs only for the active project, as today;
  - a `NeedsYou` transition on a non-active chat pushes the window notification `chats.needs_you` with the title.
- **Idle:** every 30 s, `idle_to_close` stops the quiet ones in the background. Their `Chat` stays in memory.
- **Stop, Retry, Restart, the fixes of 2A.1 and the banner** act on the active chat's process.
- **Folder change and quit:** stop every live chat off the UI thread. Quit with working chats asks first (`chats.quit_working`).
- **Delete:** stop its process, remove it from the index, save.

- [ ] **Step 1:** Implement. The pure parts are tested in Tasks 2–4.
- [ ] **Step 2:** The full suite, clippy and the release build pass.
  - Manual check with the real adapter: two chats, one thinking while the other is read; restart ZeusCode; reopen the first and see its history.
  - Check the usage panel: never more than 3 Claude processes.
  - Describe what was seen in the report.
- [ ] **Step 3: Commit.** `feat(2B): varios chats a la vez, retomados al volver a abrir ZeusCode`

### Task 7: big diff view

**Files:**
- Create `crates/zeus-app/src/ui/big_diff.rs`.
- Modify `ui/assistant_card.rs` (the "Ver en grande" button) and `ui/workspace.rs` (one arm in the center `match` of `render`, and the field `big_diff: Option<Entity<BigDiff>>`).

**Interfaces:**
```rust
pub struct BigDiff { /* chat id, tool id, diffs, current hunk */ }
pub enum BigDiffEvent { Answer { chat_id: String, tool_id: String, option_id: Option<String> }, Close }
pub fn hunks(lines: &[DiffLine]) -> Vec<std::ops::Range<usize>>; // pure: runs of Added/Removed separated by ≥ 1 Same line
```
- **Look:**
  - the page's diff style: a number column `#323a55`, added and removed backgrounds at 7 %, strike-through on removed lines, mono 12.5 px;
  - a header with the file name, "bloque n de m", and ↑/↓ buttons (also the keys `k`/`j` and the arrows);
  - the same wide Aceptar / Rechazar as the card. Aceptar sends `allow_once`, through the same `answer_permission` path.
- Esc closes the view without answering.
- It is only reachable from a card that is still `Waiting`.

- [ ] **Step 1: Failing tests.** `hunks` cases: all same → none; two separate changes → 2; adjacent added + removed → 1.
- [ ] **Step 2:** Run them; they FAIL. **Step 3:** Implement. **Step 4:** Tests, clippy and the release build pass, plus a screenshot.
- [ ] **Step 5: Commit.** `feat(ui): vista grande del diff con navegación por bloques`

### Task 8: Codex as architecture only

**Files:** `crates/zeus-agent/src/setup.rs`, `crates/zeus-app/src/ui/chat_list.rs`.

- Add `pub fn find_codex_acp() -> Option<PathBuf>`: a `codex-acp` or `codex-acp.exe` on PATH, and nothing else. Add `launch_command_for(kind, …)`, which for `Codex` uses that binary with no adapter install.
- "＋ Nuevo" shows a small agent menu (Claude / Codex) **only** when `find_codex_acp()` is `Some`. Otherwise it creates a Claude chat directly.
- No install button for Codex in this plan.

- [ ] **Step 1: Failing test.** `find_codex_in` (a pure helper over candidate dirs, like `find_claude_in`): found and not found.
- [ ] **Step 2:** Run it; it FAILS. **Step 3:** Implement. **Step 4:** Tests and clippy pass.
- [ ] **Step 5: Commit.** `feat(agent): Codex preparado (solo si está instalado)`
