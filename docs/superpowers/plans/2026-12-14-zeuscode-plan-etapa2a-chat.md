# ZeusCode Etapa 2-A — un chat con Claude Code por ACP

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** An "Asistente" panel on the right where the user chats with Claude Code over ACP: live text, visible tool rows, permission cards with a red/green diff (✓ Aceptar / Rechazar), a one-step connect flow, and Detener. Built on branch `etapa2a`.

**Architecture:** A new GPUI-free crate `zeus-agent` owns the adapter process and the ACP client. It runs on its own thread with a small async runtime and talks to the UI only through channels (`AgentEvent` out; `AgentCmd` and permission replies in). In `zeus-app`, a pure model `model/chat.rs` folds events into a conversation. A thin view `ui/assistant.rs` draws it, and `workspace.rs` wires the panel, the connect flow, saving and reloading.

**Tech Stack:** Rust, GPUI + gpui-component (`gpui_kit` rev 8a76aa0), crate `agent-client-protocol` 5.9 (new), `tokio` current_thread (new for this crate; already in the lockfile, 1.54), `similar` 2 (new), `serde_json`. Adapter: npm `@zed-industries/claude-agent-acp@0.23.1`, launched with `node`.

**Spec:** `docs/superpowers/specs/2026-12-14-zeuscode-etapa2a-chat-design.md` (decision §9: option A, so `settingSources` is never passed).

## Global Constraints
- Build and test ONLY with `script\build.cmd` / `script\test.cmd`, from Git Bash: `cmd //c "script\\test.cmd"` for everything, `cmd //c "script\\build.cmd test --release -p zeus-agent"` for one crate.
- Clippy clean: `cmd //c "script\\build.cmd clippy --release --workspace --tests -- -D warnings"`.
- The running `zeuscode.exe` locks the build. Kill only the PID you launched.
- Never block the UI thread. The process, the protocol and file reads run off it. The agent thread never waits on the UI, except for permission answers.
- Every visible string goes through `t`/`tf`. Keys go at the end of `crates/zeus-core/locales/es.toml` and `en.toml`, as flat keys with the `ai.` prefix.
- ZeusCode never reads, stores or logs tokens, and never opens `~/.claude`. Login happens in Claude Code (`claude` → `/login`).
- The adapter version is pinned: `@zed-industries/claude-agent-acp@0.23.1`, installed under `%LOCALAPPDATA%\ZeusCode\tools\acp`.
- Launch: `node <tools>\acp\node_modules\@zed-industries\claude-agent-acp\dist\index.js`, with no `.cmd` and no `cmd /c`. cwd = project root. The PID goes into the Job via `zeus_core::job::adopt`, and the console window is hidden with `zeus_core::runner::no_console_window`.
- `initialize` client capabilities: `fs.readTextFile=false`, `fs.writeTextFile=false`, `terminal=false`, `_meta: {"terminal-auth": true}`.
- Immediately after `session/new`: `session/set_mode` with `modeId: "default"`. Do NOT send `_meta.claudeCode.options.settingSources` (decision A).
- Rechazar is the default button (Esc). "Permitir siempre" is a small third button, never preselected.
- ZeusCode stays under 300 MB of RAM. The adapter shows as a child process in the usage monitor.
- No AI attribution in commits.

## Review Focus
1. **A permission is pending when the user changes folder, closes ZeusCode or presses Detener.** The permission is answered `cancelled`, the card shows "cancelado", the process ends, and nothing hangs. → Task 3 `cancel_answers_pending_permission_cancelled`; Task 5 `shutdown_with_pending_permission_ends_process`.
2. **A long answer (thousands of chunks) or 1 MB of adapter stderr.** The UI drains events in batches with one `notify` per batch, chunks merge into one bubble, and stderr is drained so the pipe never fills. → Task 6 `many_chunks_make_one_bubble`; Task 5 `noisy_stderr_does_not_block`.
3. **Paths with spaces or accents** (`C:\Users\Juan Pérez\mis proyectos`), both in the project root and in `LOCALAPPDATA`. Paths are passed as `Command` args, never joined into a string. → Task 1 `launch_keeps_paths_with_spaces`; Task 2 runs the fake agent with a cwd containing `"a b é"`.
4. **The user keeps typing in a dirty tab after the card appears.** "Guardar y aceptar" saves the text as it is at the click, not when the card appeared. → Task 6 `accept_action_depends_on_dirty_at_click`; Task 8 reads the editor text inside the click handler.
5. **Unknown or odd updates** (a `tool_call_update` for an id never seen, an unknown `sessionUpdate` kind, a non-text content block). They are ignored or shown generically, never a panic. → Task 3 `unknown_updates_are_ignored`; Task 6 `update_for_unknown_tool_is_ignored`.

---

### Task 0: Spike: the ACP crate against the real adapter (30 min, throwaway)

**Files:**
- Create: `docs/spikes/2026-12-14-spike-2a-acp.md` (the only thing kept)

- [ ] **Step 1: Install the adapter** into the real tools dir: `npm install --prefix "%LOCALAPPDATA%\ZeusCode\tools\acp" @zed-industries/claude-agent-acp@0.23.1`. Expected: `...\node_modules\@zed-industries\claude-agent-acp\dist\index.js` exists.
- [ ] **Step 2: Scratch binary** (in the scratchpad, not the repo) with `agent-client-protocol = "5.9"`. It launches the adapter, runs `initialize` → `session/new` (cwd = a temp folder) → `session/set_mode default` → `session/prompt "decí hola"`, and prints every notification.
- [ ] **Step 3: Write the spike note.** Record:
  - the exact crate types (`ClientSideConnection`, the `Client` trait and its methods, the content block / update / permission types);
  - the runtime and the I/O adapters the crate needs (for example `LocalSet` + `tokio_util::compat`);
  - the `agentCapabilities.promptCapabilities.embeddedContext` value;
  - the `modes.availableModes` ids;
  - the error code and data on `auth_required`;
  - the JSON shape of one `tool_call` and one `session/request_permission` for an edit.
- [ ] **Step 4: Gate.** If the crate cannot run on one thread with a current-thread runtime, or its API cannot answer a permission asynchronously, stop using it. Write the JSON-RPC loop by hand instead, following the zeus-lsp `jsonrpc.rs` framing but newline-delimited, as ACP uses. Ledger that as a Ruling. Either way, the public API of Tasks 1–5 does not change.
- [ ] **Step 5: Commit.** `docs(2A): spike del protocolo ACP con el adaptador real`

### Task 1: Crate `zeus-agent`: types, setup paths, diff

**Files:**
- Create: `crates/zeus-agent/Cargo.toml` (deps: `zeus-core`, `agent-client-protocol = "5.9"`, `tokio` with `rt`, `process`, `io-util`, `sync`, `macros`, `time`, `similar = "2"`, `serde_json`, plus whatever the spike names; dev-deps none), `src/lib.rs`, `src/types.rs`, `src/setup.rs`, `src/diff.rs`
- Test: `crates/zeus-agent/tests/setup.rs`, `crates/zeus-agent/tests/diff.rs`

**Interfaces (Produces; used by every later task):**
```rust
// types.rs
pub enum ToolKind { Read, Edit, Delete, Move, Search, Execute, Think, Fetch, Other }
pub enum ToolStatus { Pending, InProgress, Completed, Failed }
pub struct FileDiff { pub path: PathBuf, pub old_text: Option<String>, pub new_text: String }
pub struct ToolInfo { pub id: String, pub title: String, pub kind: ToolKind, pub status: ToolStatus,
                      pub detail: String /* command, query or text output */, pub diffs: Vec<FileDiff> }
pub struct ToolUpdate { pub id: String, pub title: Option<String>, pub status: Option<ToolStatus>,
                        pub detail: Option<String>, pub diffs: Vec<FileDiff> }
pub enum PermKind { AllowOnce, AllowAlways, RejectOnce, RejectAlways }
pub struct PermOption { pub id: String, pub name: String, pub kind: PermKind }
pub enum PermissionAnswer { Selected(String), Cancelled }
pub struct PermissionReply(/* oneshot::Sender<PermissionAnswer> */); // fn answer(self, a: PermissionAnswer); Drop without answer = Cancelled
pub enum StopReason { EndTurn, Cancelled, MaxTokens, Refusal, Other(String) }
pub enum AgentEvent { Ready, Text(String), Thought(String), ToolCall(ToolInfo), ToolUpdate(ToolUpdate),
                      Permission { tool: ToolInfo, options: Vec<PermOption>, reply: PermissionReply },
                      TurnEnded(StopReason), NeedsLogin, Died(String) }
pub enum PromptPart { Text(String),
                      File { path: PathBuf, unsaved_text: Option<String> },
                      Selection { path: PathBuf, first_line: u32, last_line: u32, text: String } }
// setup.rs
pub const ADAPTER_PACKAGE: &str = "@zed-industries/claude-agent-acp@0.23.1";
pub fn tools_dir(local_app_data: &Path) -> PathBuf;          // <lad>\ZeusCode\tools\acp
pub fn adapter_entry(tools: &Path) -> PathBuf;               // <tools>\node_modules\@zed-industries\claude-agent-acp\dist\index.js
pub fn adapter_installed(tools: &Path) -> bool;              // adapter_entry(tools).is_file()
pub fn install_args(tools: &Path) -> Vec<OsString>;          // ["install", "--prefix", <tools>, ADAPTER_PACKAGE]
pub fn launch_command(node: &Path, tools: &Path, cwd: &Path) -> std::process::Command; // node <entry>, cwd, piped stdio, no console window
pub fn find_node() -> Option<PathBuf>;                       // node.exe on PATH
// diff.rs
pub enum LineKind { Same, Removed, Added }
pub struct DiffLine { pub kind: LineKind, pub text: String }
pub fn diff_lines(old: Option<&str>, new: &str) -> Vec<DiffLine>; // similar::TextDiff::from_lines
pub fn compact(lines: &[DiffLine], context: usize) -> Vec<Option<DiffLine>>; // None = "…" gap
```

- [ ] **Step 1: Failing tests.**
  - `tools_dir_is_under_zeuscode`: `tools_dir(Path::new(r"C:\L"))` == `C:\L\ZeusCode\tools\acp`.
  - `install_args_pin_version`: the last arg == `"@zed-industries/claude-agent-acp@0.23.1"`, and `--prefix` is followed by the tools path, unquoted.
  - `launch_keeps_paths_with_spaces`: `launch_command(Path::new(r"C:\n\node.exe"), Path::new(r"C:\Juan Pérez\acp"), Path::new(r"C:\a b é"))` has `get_program()` == the node path, a single arg ending in `dist\index.js` that contains `Juan Pérez`, and `get_current_dir()` == `C:\a b é`.
  - `diff_marks_removed_and_added`: `diff_lines(Some("a\nb\nc\n"), "a\nB\nc\n")` → kinds `[Same, Removed, Added, Same]` and texts `a b B c`.
  - `new_file_is_all_added`: `diff_lines(None, "x\ny\n")` → two `Added`.
  - `compact_hides_far_unchanged_lines`: 20 Same, 1 Removed, 20 Same with `context = 2` → 2 + 1 + 2 lines with one `None` at each end.
- [ ] **Step 2: Run them.** `cmd //c "script\\build.cmd test --release -p zeus-agent"`. Expected: they FAIL to compile (the functions do not exist yet).
- [ ] **Step 3: Implement** the types, `setup.rs` and `diff.rs`. Note: spec §5.2 checks for the `.cmd` shim, but ZeusCode launches `dist\index.js`, so `adapter_installed` checks that file instead; ledger this as a Ruling. Add the crate to the workspace (it is picked up by `members = ["crates/*"]`).
- [ ] **Step 4: Run them.** Same command. Expected: 6 PASS.
- [ ] **Step 5: Commit.** `feat(agent): crate zeus-agent con tipos, rutas del adaptador y diff por línea`

### Task 2: Fake agent + session start + live text

**Files:**
- Create: `crates/zeus-agent/src/bin/zeus-fake-acp.rs`. A scripted ACP agent over stdio with newline-delimited JSON-RPC, written by hand so it does not depend on the crate under test. The scenario comes from env `FAKE_ACP_SCENARIO`, and every message it receives is appended to the file in env `FAKE_ACP_LOG` (one JSON per line).
- Create: `crates/zeus-agent/src/client.rs` (the thread, the runtime, the connection), `src/handle.rs`
- Test: `crates/zeus-agent/tests/session.rs`, with a helper `fn start(scenario) -> (AgentHandle, Receiver<AgentEvent>, PathBuf /*log*/)` that uses `env!("CARGO_BIN_EXE_zeus-fake-acp")` and a temp cwd `"a b é"`.

**Interfaces:**
- Consumes: Task 1 types.
- Produces:
```rust
pub struct AgentHandle { /* cmd sender, pid, thread */ }
impl AgentHandle {
    pub fn start(cmd: std::process::Command) -> std::io::Result<(AgentHandle, std::sync::mpsc::Receiver<AgentEvent>)>;
    pub fn pid(&self) -> u32;
    pub fn prompt(&self, parts: Vec<PromptPart>);
    pub fn cancel(&self);
    pub fn shutdown(self); // cancel, answer pending permissions Cancelled, kill_tree(pid), join thread
}
```
  `start` spawns the process and calls `job::adopt(pid)`, then starts a `std::thread` running a tokio `current_thread` runtime. That thread does `initialize` → `session/new {cwd, mcpServers: []}` → `session/set_mode default`, then sends `AgentEvent::Ready`. Stderr is drained on its own thread and dropped.

Fake scenarios used by Tasks 2–5:

| scenario | behavior |
|---|---|
| `hello` | normal handshake. `session/prompt` → chunks `"Ho"`, `"la"`, `" Juan"`, then `stopReason: end_turn` |
| `permission` | prompt → `tool_call` (kind `edit`, pending, diff `a.txt` "uno\n"→"dos\n"), then `session/request_permission` with options allow_always / allow_once / reject_once. After the answer: `tool_call_update` completed (if allowed) or failed, then `end_turn` |
| `allowed` | prompt → `tool_call` kind `execute` title "`python x.py`" → `tool_call_update` completed with text output, with no permission request → `end_turn` |
| `slow` | prompt → a chunk every 50 ms until `session/cancel`, then `stopReason: cancelled` |
| `slow_permission` | like `permission`, but never ends on its own. On `session/cancel` it expects the permission answer `cancelled`, then `stopReason: cancelled` |
| `auth` | `session/new` → error `-32000` "Authentication required" |
| `die` | prompt → one chunk, then exit(3) |
| `noisy` | writes 1 MB to stderr, sends a `tool_call_update` for unknown id `zz` and an update with `sessionUpdate: "plan"`, then behaves like `hello` |

- [ ] **Step 1: Failing tests.**
  - `initialize_advertises_terminal_auth_without_fs`: after `Ready`, the log's `initialize` params have `clientCapabilities.fs.readTextFile == false`, `fs.writeTextFile == false`, `terminal == false` and `_meta["terminal-auth"] == true`.
  - `sets_default_mode_after_new_session`: the log's method order starts `initialize, session/new, session/set_mode`. `set_mode.modeId == "default"`, and `session/new` has no `_meta.claudeCode.options.settingSources`.
  - `streams_text_in_order`: scenario `hello`, then `prompt([Text("hola")])`. The events after `Ready` are `Text("Ho")`, `Text("la")`, `Text(" Juan")` and `TurnEnded(EndTurn)`, received within 5 s.
- [ ] **Step 2: Run.** `cmd //c "script\\build.cmd test --release -p zeus-agent --test session"`. Expected: FAIL (`AgentHandle` is missing).
- [ ] **Step 3: Implement** the fake agent and `AgentHandle` / `client.rs`, using the types the spike recorded.
- [ ] **Step 4: Run.** Same command. Expected: 3 PASS.
- [ ] **Step 5: Commit.** `feat(agent): cliente ACP en su propio hilo, modo default y texto en vivo (con agente falso)`

### Task 3: Tools, permissions, cancel

**Files:**
- Modify: `crates/zeus-agent/src/client.rs`: map `tool_call` / `tool_call_update` / `agent_thought_chunk`, plus the `request_permission` handler that sends `AgentEvent::Permission` and awaits its `PermissionReply`.
- Test: `crates/zeus-agent/tests/permissions.rs`

- [ ] **Step 1: Failing tests.**
  - `permission_carries_diff`: scenario `permission`. The `Permission` event's `tool.kind == Edit` and `tool.diffs[0]` has `old_text == Some("uno\n")` and `new_text == "dos\n"`. The options have the three kinds in the agent's order.
  - `accepted_permission_selects_allow_once`: answer `Selected(<id of AllowOnce>)`. The log's permission response is `{"outcome":{"outcome":"selected","optionId":<that id>}}`, then `ToolUpdate{status: Some(Completed)}` and `TurnEnded(EndTurn)`.
  - `rejected_permission_selects_reject`: same, with the RejectOnce id. Then `ToolUpdate{status: Some(Failed)}`.
  - `dropped_reply_answers_cancelled`: dropping the `PermissionReply` logs `{"outcome":{"outcome":"cancelled"}}`.
  - `tool_without_permission_arrives_as_toolcall`: scenario `allowed` gives `ToolCall{kind: Execute}`, then `ToolUpdate{status: Completed}`, with no `Permission` event.
  - `cancel_sends_session_cancel`: scenario `slow`. `cancel()` after the first chunk puts `session/cancel` in the log, and `TurnEnded(Cancelled)` arrives.
  - `cancel_answers_pending_permission_cancelled`: scenario `slow_permission`. Keep the reply unanswered and call `cancel()`. The log shows the outcome `cancelled`, and `TurnEnded(Cancelled)` arrives.
  - `unknown_updates_are_ignored`: scenario `noisy` still yields the three `Text` events and `TurnEnded(EndTurn)`, and the `zz` update is passed on as a `ToolUpdate` (the chat model drops it).
- [ ] **Step 2: Run.** `cmd //c "script\\build.cmd test --release -p zeus-agent --test permissions"`. Expected: FAIL.
- [ ] **Step 3: Implement.** `cancel()` sends `session/cancel` and also answers every pending reply with `Cancelled` from the agent thread, which keeps its own list of open permission senders.
- [ ] **Step 4: Run.** Expected: 8 PASS, and `session` is still green.
- [ ] **Step 5: Commit.** `feat(agent): herramientas, pedidos de permiso con diff y Detener`

### Task 4: What a prompt carries (file, unsaved text, selection)

**Files:**
- Create: `crates/zeus-agent/src/prompt.rs`: `pub fn to_blocks(parts: &[PromptPart], embedded_ok: bool) -> Vec<serde_json::Value>` (ACP ContentBlock JSON, converted to the crate's type with `serde_json::from_value` at the call site).
- Test: `crates/zeus-agent/tests/prompt.rs`

Rules:
- `Text` → `{"type":"text","text":…}`.
- A saved `File` → `{"type":"resource_link","uri":"file:///…","name":<file name>}`.
- An unsaved `File` → `{"type":"resource","resource":{"uri":"file:///…","mimeType":"text/plain","text":<unsaved_text>}}`.
- A `Selection` → a `resource` with uri `file:///…#L{first}-{last}` and the selected text.
- If `embedded_ok` is false (from `initialize`), resources become a `text` block: "```<path>:<first>-<last>\n<text>\n```".
- URIs use forward slashes and percent-encode spaces and non-ASCII, for example `file:///C:/a%20b%20%C3%A9/x.ts`.

- [ ] **Step 1: Failing tests.**
  - `unsaved_file_travels_as_embedded_resource`
  - `saved_file_travels_as_resource_link`
  - `selection_uri_has_line_range` (`#L3-7`)
  - `without_embedded_context_falls_back_to_text`
  - `uri_encodes_spaces_and_accents`
  - Add one more case to `tests/session.rs`: `prompt_sends_blocks_in_order` (scenario `hello`; the log's `session/prompt.prompt[0].type == "text"` and `[1].type == "resource"`).
- [ ] **Step 2: Run** `-p zeus-agent`. Expected: the new tests FAIL.
- [ ] **Step 3: Implement** `to_blocks`, and use it in `AgentHandle::prompt` with the `embedded_ok` value saved from `initialize`.
- [ ] **Step 4: Run.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(agent): el mensaje lleva el archivo activo, su texto sin guardar o la selección`

### Task 5: Login, crash, shutdown, real adapter

**Files:**
- Modify: `crates/zeus-agent/src/client.rs`, `src/handle.rs`
- Test: `crates/zeus-agent/tests/lifecycle.rs`, `crates/zeus-agent/tests/real_adapter.rs` (`#[ignore]`)

- [ ] **Step 1: Failing tests.**
  - `auth_required_gives_needs_login`: scenario `auth` gives exactly `NeedsLogin`, never `Ready`.
  - `agent_exit_gives_died`: scenario `die`, prompt. `Text`, then `Died(msg)` where `msg` names exit code 3, within 5 s.
  - `shutdown_with_pending_permission_ends_process`: scenario `slow_permission`, waiting at the `Permission` event. `shutdown()` returns within 3 s, the pid no longer exists (check with `sysinfo` or `tasklist /FI "PID eq n"`), and the log shows the outcome `cancelled`.
  - `noisy_stderr_does_not_block`: scenario `noisy` reaches `TurnEnded(EndTurn)` within 5 s.
  - `real_adapter_says_something` (`#[ignore]`): it uses `find_node()`, `tools_dir(%LOCALAPPDATA%)` and a temp cwd, prompts "Respondé solo: ok", and expects at least one `Text` and then `TurnEnded` within 120 s.
- [ ] **Step 2: Run** `-p zeus-agent --test lifecycle`. Expected: FAIL.
- [ ] **Step 3: Implement.** Map `auth_required` (code `-32000`, per the spike) to `NeedsLogin`. Process exit or EOF becomes `Died("<code>")`. `shutdown` = cancel + `kill_tree(pid)` + join with a timeout.
- [ ] **Step 4: Run** `-p zeus-agent`, then the real one once by hand: `cmd //c "script\\build.cmd test --release -p zeus-agent --test real_adapter -- --ignored"`. Expected: all PASS. Write the real run's result in the ledger.
- [ ] **Step 5: Commit.** `feat(agent): login pendiente, caída del agente, cierre limpio y prueba con el adaptador real`

### Task 6: Chat model (pure, in zeus-app)

**Files:**
- Create: `crates/zeus-app/src/model/chat.rs` (export it in `model/mod.rs`). Add `zeus-agent` to the `zeus-app` deps.
- Test: `crates/zeus-app/tests/chat.rs`

**Interfaces:**
```rust
pub enum PermState { Waiting, Accepted, Rejected, Cancelled }
pub struct PermCard { pub tool_id: String, pub options: Vec<PermOption>, pub state: PermState }
pub enum Item { User(String), Assistant(String), Thought(String),
                Tool { info: ToolInfo, auto_allowed: bool, open: bool }, Permission(PermCard),
                Notice(&'static str /* locale key */, String /* arg */) }
pub enum Phase { Connecting, Ready, Busy, NeedsLogin, Dead(String) }
pub struct Chat { pub items: Vec<Item>, pub phase: Phase, /* asked: HashSet<String> */ }
impl Chat {
    pub fn user_sent(&mut self, text: &str);                 // phase → Busy
    pub fn apply(&mut self, ev: &AgentEvent) -> Applied;     // the PermissionReply is taken out by the caller before apply
    pub fn resolve_permission(&mut self, tool_id: &str, state: PermState);
    pub fn cancel_waiting(&mut self);                        // every Waiting → Cancelled
    pub fn edited_paths(&self, tool_id: &str) -> Vec<PathBuf>; // diffs' paths of a completed Edit/Delete/Move
}
pub struct Applied { pub completed_edit: Option<String> /* tool id */ }
pub enum AcceptAction { Allow, SaveThenAllow }
pub fn accept_action(target_dirty: bool) -> AcceptAction;
pub fn should_autoscroll(offset_from_bottom: f32) -> bool;  // true when < 24 px
```
Rules:
- `Text` appends to the last `Assistant` item if it is the last item; otherwise it starts one. `Thought` works the same way with `Thought`.
- `ToolCall` pushes a `Tool`. `ToolUpdate` merges into the tool with that id; an unknown id is ignored.
- `Permission` pushes a `PermCard`, and its tool id goes into `asked`.
- When a tool of kind Edit, Delete, Move or Execute reaches Completed and its id is not in `asked`, it gets `auto_allowed = true`.
- `TurnEnded` → `Ready`. `NeedsLogin` → `NeedsLogin`. `Died(m)` → `Dead(m)`, `cancel_waiting()`, and a `Notice("ai.died", m)`.

- [ ] **Step 1: Failing tests.**
  - `many_chunks_make_one_bubble`: 5000 `Text("x")` give one `Assistant` of length 5000.
  - `text_after_tool_starts_new_bubble`
  - `update_for_unknown_tool_is_ignored`
  - `config_allowed_execute_is_marked`: ToolCall Execute + update Completed with no Permission → `auto_allowed == true`.
  - `asked_edit_is_not_marked`
  - `read_is_never_marked`
  - `died_cancels_waiting_cards`
  - `completed_edit_reports_paths`: `Applied.completed_edit == Some(id)` and `edited_paths(id) == [a.txt]`.
  - `accept_action_depends_on_dirty_at_click`: `accept_action(true) == SaveThenAllow`, `accept_action(false) == Allow`.
  - `autoscroll_only_near_bottom`: 10. → true, 200. → false.
- [ ] **Step 2: Run** `cmd //c "script\\build.cmd test --release -p zeus-app --test chat"`. Expected: FAIL.
- [ ] **Step 3: Implement** `model/chat.rs`.
- [ ] **Step 4: Run.** Expected: 10 PASS.
- [ ] **Step 5: Commit.** `feat(chat): modelo de la conversación (burbujas, herramientas, permisos, marcado "permitido por tu configuración")`

### Task 7: The Asistente panel (view)

**Files:**
- Create: `crates/zeus-app/src/ui/assistant.rs` (export it in `ui/mod.rs`)
- Locales: the `ai.*` keys below, in `es.toml` and `en.toml`

**Interfaces:**
- Consumes: `Chat`, `Item`, `Phase`, `PermState`, `diff_lines` / `compact` (Task 1), `should_autoscroll`.
- Produces: `pub struct AssistantPanel` (GPUI entity) with:
  - `pub fn new(cx) -> Self`
  - `pub fn chat_mut(&mut self) -> &mut Chat`
  - `pub fn set_attachment(&mut self, a: Option<Attachment>)`, where `pub struct Attachment { pub path: PathBuf, pub label: String, pub unsaved: bool, pub selection: Option<(u32, u32)> }`
  - `pub fn focus_input(&self, window, cx)`
- It emits `pub enum AssistantEvent { Send { text: String, attach: bool }, Stop, Close, Answer { tool_id: String, option_id: Option<String> /* None = Rechazar via reject option */, save_first: bool }, Install, OpenLogin, Retry, Restart }`.

Look (from `.assist` in `zeuscode-web/index.html`, H-80):
- **Header:** an "AI" circle, "Claude Code", the phase (`ai.thinking` / `ai.ready`), and the buttons ⏹ (`ai.stop`, only while Busy) and ✕ (`ai.close`).
- **Bubbles:**
  - User bubbles on the right, background `theme.yellow.opacity(0.12)`.
  - Assistant bubbles on the left. Code inside ``` fences is drawn mono on `theme.secondary`; `**bold**` and `` `code` `` are drawn inline.
  - Each bubble and each code block has a "Copiar" button (`ai.copy`, `cx.write_to_clipboard`). Bubble text cannot be selected.
- **Thoughts:** a collapsed row "💭 pensando…" (`ai.thought`).
- **Tool rows:** "▸ {title}" with ⏳ / ✓ / ✖. A click toggles `open` and shows `detail` in mono. `auto_allowed` adds a muted chip `ai.auto_allowed` = "permitido por tu configuración de Claude". Completed edits that were auto-allowed show their compact diff.
- **Permission card:**
  - A border on `theme.yellow`. The title is `ai.perm.edit` "Quiere editar {file}" or `ai.perm.run` "Quiere correr un comando".
  - The body is the compact diff (Removed in `theme.red`, Added in `theme.green`, `…` for gaps) or the command in mono.
  - Buttons: ✓ Aceptar (`ai.accept`, or `ai.save_accept` "Guardar y aceptar" when the target tab is dirty, which the workspace passes in through a `dirty_paths: HashSet<PathBuf>` field) and Rechazar (`ai.reject`, the primary style, also on Esc). There is a small `ai.allow_always` button only when an AllowAlways option exists.
  - A resolved card shows `ai.accepted` / `ai.rejected` / `ai.cancelled` (struck through) and no buttons.
- **Composer:**
  - A multi-line `Input`. Enter sends and Shift+Enter adds a new line.
  - A chip "📎 {label}" with ✕, plus `ai.unsaved` "(sin guardar)" and `ai.lines` "líneas {a}–{b}".
  - While Busy, the Send button becomes ⏹ Detener.
- **Scroll:** a `ScrollHandle`. After each batch, scroll to the bottom only if `should_autoscroll`.
- **States before the chat** (Phase plus flags the workspace sets):
  - `ai.no_folder` "Abrí una carpeta para hablar con Claude Code".
  - `ai.need_node` plus the Node link (like `newp.need_node`).
  - `ai.install_title` "Conectar Claude Code", the exact npm command in mono, and the button `ai.install`.
  - `ai.installing`.
  - `ai.login_title` "Iniciá sesión en Claude Code", `ai.login_hint` "Se abre la terminal con `claude`: escribí /login y seguí los pasos", and the buttons `ai.open_terminal` and `ai.retry` "Revisar de nuevo".
  - `ai.connecting`.
  - `Dead`: `ai.died` "Claude Code se cerró: {msg}" and `ai.restart` "Reiniciar chat".
- **Other keys:** `ai.title` "Asistente", `ai.placeholder` "Escribile a Claude…", `ai.status_button` "✨ IA", `cmd.toggle_assistant` "Asistente".

- [ ] **Step 1: Failing test.** In `crates/zeus-app/tests/smoke.rs` (or the locale test there, if one exists), add `ai_keys_exist_in_both_languages`: every `ai.*` key listed above resolves to a non-key string in `es` and `en`.
- [ ] **Step 2: Run** `-p zeus-app --test smoke`. Expected: FAIL.
- [ ] **Step 3: Implement** the view and the locale keys. Render the list with `v_flex` over `chat.items`; virtualizing is not needed in the 2-A.
- [ ] **Step 4: Run** the test and clippy. Expected: PASS, clippy exit 0.
- [ ] **Step 5: Commit.** `feat(ui): panel Asistente con burbujas, herramientas, tarjeta de permiso y caja de texto`

### Task 8: Wiring in the workspace

**Files:**
- Modify: `crates/zeus-app/src/model/commands.rs` (add `CommandId::ToggleAssistant`, `"cmd.toggle_assistant"`, `Some("Ctrl+L")`)
- Modify: `crates/zeus-app/src/model/settings.rs` (add `#[serde(default)] pub assistant_width: Option<f32>`)
- Modify: `crates/zeus-app/src/ui/terminal_view.rs` (add `pub fn type_text(&mut self, text: &str, cx)`: Ctrl+U, then the text, with no `\r`)
- Modify: `crates/zeus-app/src/ui/workspace.rs`
- Test: `crates/zeus-app/tests/commands.rs`, `crates/zeus-app/tests/settings.rs`

Workspace behavior:
- **Fields:** `assistant: Entity<AssistantPanel>`, `assistant_open: bool`, `agent: Option<AgentHandle>`, `agent_rx: Option<Receiver<AgentEvent>>`, `replies: HashMap<String, PermissionReply>`.
- **Layout:** `h_resizable("main")` gets a third `resizable_panel().size(px(settings.assistant_width.unwrap_or(380.))).size_range(px(300.)..px(720.)).visible(assistant_open)`. Its width is saved on resize, the same way as `bottom_resized`. The map's full-screen mode stays as it is.
- **Toggle:** `actions!` gets `ToggleAssistant`, bound to `KeyBinding::new("ctrl-l", ToggleAssistant, None)`. Ver → Asistente, the palette entry, and an `ai.status_button` button in `render_status` all toggle `assistant_open`. Opening the panel focuses the input and runs `ensure_agent`.
- **`ensure_agent`** (only if a root is open and `agent` is None), off the UI thread for the file checks:
  - no `find_node()` → need-node state;
  - `!adapter_installed` → install state;
  - otherwise `AgentHandle::start(launch_command(node, tools, root))` and a `cx.spawn` loop that drains `agent_rx` every 33 ms with `try_iter`. It applies every event in the batch, takes each `PermissionReply` into `replies`, and calls `cx.notify()` once per batch. The loop ends when the receiver disconnects.
- **Install:** run `npm` + `install_args` through `spawn_output` (`Command::new("cmd")` with `raw_arg("/C npm …")` like `create_project`, quoting the prefix path). When it ends, use `generator_outcome` as `create_project` does: success → `ensure_agent`; failure → keep the install state with the output visible.
- **Login:** `OpenLogin` → `open_terminal` and then `type_text("claude")`. `Retry` → drop the agent and `ensure_agent`.
- **Send:**
  - `chat.user_sent(text)`.
  - The parts are `Text(text)`, plus, if `attach` is set: a `Selection` if the editor has a selection, otherwise a `File` with `unsaved_text = Some(editor text)` when the active tab is dirty.
  - Then `agent.prompt(parts)`.
  - The attachment chip follows the active tab, its dirty flag and the editor selection, and is refreshed in the same place the status bar reads the active tab.
- **Stop:** `agent.cancel()`, `chat.cancel_waiting()`, and drop all `replies` (they become `Cancelled`).
- **Answer:**
  - Read the target tab's dirty state *at the click*.
  - If `save_first` and dirty, run `save_tabs(Some(path))`; if the save fails, answer reject and add `Notice("ai.save_failed")`.
  - Then `replies.remove(id).answer(Selected(option))`, where Rechazar picks the RejectOnce option id, and `chat.resolve_permission`.
- **After `Applied.completed_edit`:** for each path in `edited_paths`, a clean open tab reloads from disk (reuse `Tabs::refresh_saved`), a dirty tab is left alone, and the tree and Git are refreshed.
- **Folder change (`open_folder`) and `shutdown()`:** `agent.take().shutdown()` on a background thread, `chat` reset to empty, `replies` cleared.
- **Close (✕):** only hides the panel; nothing is cancelled.
- **Usage monitor:** label the agent pid `ai.usage_label` "Claude Code" in the labels map (next to `usage.lsp`).

- [ ] **Step 1: Failing tests.**
  - `assistant_command_has_ctrl_l`: `spec(CommandId::ToggleAssistant).shortcut == Some("Ctrl+L")`.
  - `assistant_width_roundtrips`: `Settings { assistant_width: Some(420.), .. }` saves and loads equal, and an old file without the key loads `None`.
- [ ] **Step 2: Run** `-p zeus-app --test commands --test settings`. Expected: FAIL.
- [ ] **Step 3: Implement** the wiring above.
- [ ] **Step 4: Full check.** Run `cmd //c "script\\test.cmd"` and clippy. Expected: all green. Then build the release binary and launch it. Manually, in a scratch Next project:
  - (a) Ctrl+L opens the panel, which connects or offers the install;
  - (b) ask for a small edit, see the card with the diff, and Aceptar: the file changes and the clean tab reloads;
  - (c) ask for another edit and press Rechazar: the file stays the same;
  - (d) Detener in the middle of a long answer;
  - (e) with the tab dirty, the card says "Guardar y aceptar";
  - (f) the usage monitor shows "Claude Code".

  Record each result in the ledger. What cannot be checked by hand stays for Juan's manual test.
- [ ] **Step 5: Commit.** `feat(2A): asistente con Claude Code (Ctrl+L): conexión, permisos, guardar y aceptar, recarga tras editar`
