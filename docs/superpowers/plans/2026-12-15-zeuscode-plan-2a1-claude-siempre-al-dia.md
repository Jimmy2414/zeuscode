# ZeusCode 2-A.1 — Claude Code siempre al día, y errores con solución

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The chat never fails for a reason the user can't fix. ZeusCode uses the installed Claude Code, offers to install it or update it from the panel, keeps the adapter up to date, turns known errors into a notice with a fix button, and shows Claude's `/` commands with autocomplete.

**Why:**
- Juan hit "API Error: Rate limit reached" in ZeusCode while Claude Code worked in his terminal. The cause was the adapter's bundled, outdated Claude Code (2.1.83 vs the installed 2.1.347).
- His words: "tenemos que tener siempre los comandos para que siempre tenga una versión nueva, sino ese chat va a fallar y no van a saber cómo resolver". He approved this list: "dale metele".

**Architecture:**
- **`zeus-agent`** gains the pure helpers: version parsing, the adapter's installed version, error classification and the `/` commands event.
- **`model/chat.rs`** stores the commands and turns classified errors into notices with an action.
- **`ui/assistant*.rs`** draws the new setup state, the update banner, the notice buttons and the `/` popup.
- **`assistant_wiring.rs`** runs the checks off the UI thread and runs the commands in ZeusCode's terminal.

**Base:** branch `etapa2a`, after commit "fix(agent): usar el Claude Code instalado…" (adds `find_claude()` and the `CLAUDE_CODE_EXECUTABLE` env).

**Spec:**
- `docs/superpowers/specs/2026-12-14-zeuscode-etapa2a-chat-design.md` (§5.2 connect flow, §5.4 errors).
- This header is the design addendum.

## Global Constraints
- **Official tools only.**
  - Install Claude Code on Windows with `irm https://claude.ai/install.ps1 | iex`, run in ZeusCode's terminal (PowerShell). On other OSes use `curl -fsSL https://claude.ai/install.sh | bash`.
  - Update Claude Code with `claude update`.
  - The adapter package stays pinned in code (`ADAPTER_PACKAGE`). It is updated with the same `npm install --prefix … <pinned>` command.
- **Commands are typed in ZeusCode's terminal and the user presses Enter.** Use the existing `type_text`. The exception is the adapter update, which runs in the output panel like the install. ZeusCode never runs an installer silently.
- **`MIN_CLAUDE_VERSION = "2.1.300"`.** It is a constant in `setup.rs` (the 0.23.1 adapter was verified with 2.1.347). An installed Claude Code below it shows the update banner.
- **Never read files in `~/.claude`.** Version detection runs `claude --version` off the UI thread with a 10 s timeout.
- **Never block the UI thread.** Every visible string goes through `t`/`tf`, with keys at the end of `es.toml` and `en.toml`.
- **Clean build.** Build and test with `script\build.cmd` / `script\test.cmd`; clippy runs with `-D warnings`.
- No AI attribution in commits.
- **Stay off the panel's look.** Do not restyle the assistant panel; a parallel branch (`ui-pagina`) restyles it later. Add new elements with the existing styles.

## Review Focus
1. **Claude Code is installed but not on PATH** (a fresh install before a restart). `find_claude` also checks `%USERPROFILE%\.local\bin\claude.exe`, and "Revisar de nuevo" refreshes PATH (`zeus_core::job::refresh_path`). → Task 1 test `finds_claude_in_local_bin`.
2. **`claude --version` hangs or prints something unexpected.** A timeout or a parse failure means "unknown version". The user is not blocked: no banner, and the chat still connects. → Task 1 test `unparsable_version_is_unknown`.
3. **An error text matches several patterns.** Classification picks the most specific fix: auth before rate limit before a generic error. → Task 2 test `auth_wins_over_generic`.
4. **The user types `/` then keeps typing a normal message.** The popup filters as the user types and closes on a space or Esc. Enter sends the text as typed unless an item is highlighted. → Task 3 test on the pure filter `slash_filter`.
5. **The adapter update fails halfway (no network).** The old adapter still works. ZeusCode does not delete the tools folder before installing, and the version check keeps offering the update. → Task 4 manual check, plus a code-read note in the report.

---

### Task 1: zeus-agent: versions, adapter version, `/` commands

**Files:**
- Modify: `crates/zeus-agent/src/setup.rs`, `src/types.rs`, `src/client.rs`, `src/bin/zeus-fake-acp.rs`.
- Tests: `crates/zeus-agent/tests/setup.rs`, `tests/session.rs`.

**Interfaces (Produces):**
```rust
pub const MIN_CLAUDE_VERSION: &str = "2.1.300";
pub fn parse_claude_version(stdout: &str) -> Option<(u32, u32, u32)>;    // "2.1.347 (Claude Code)" → (2,1,347)
pub fn claude_version(claude: &Path) -> Option<(u32, u32, u32)>;          // runs `<claude> --version`, 10 s timeout, hidden console
pub fn is_outdated(v: (u32, u32, u32)) -> bool;                           // v < MIN_CLAUDE_VERSION
pub fn installed_adapter_version(tools: &Path) -> Option<String>;          // node_modules/@zed-industries/claude-agent-acp/package.json "version"
pub fn adapter_outdated(tools: &Path) -> bool;                            // installed version != the version pinned in ADAPTER_PACKAGE (and installed)
pub fn claude_install_line() -> &'static str;                             // per-OS official line above
// types.rs
pub struct SlashCommand { pub name: String, pub description: String, pub hint: Option<String> }
AgentEvent::Commands(Vec<SlashCommand>)                                    // from session/update "available_commands_update"
```
- `find_claude()`, from the previous fix, must also look in `%USERPROFILE%\.local\bin\claude.exe`. Add it if it is missing.

- [x] **Step 1: Failing tests.**
  - `parses_claude_version`
  - `unparsable_version_is_unknown` (`"hello"` → None)
  - `outdated_below_min` ((2,1,299) → true, (2,1,347) → false)
  - `reads_adapter_version` (temp dir containing a package.json with `"version": "0.23.1"`)
  - `adapter_outdated_when_versions_differ`
  - `finds_claude_in_local_bin` (a pure helper that takes the candidate dirs, so it is testable)
  - `install_line_is_official` (contains `claude.ai/install`)
  - Fake scenario `commands`: after `session/new`, it sends `available_commands_update` with `[{name:"compact", description:"Compact the conversation"}, {name:"review", description:"Review code", input:{hint:"files"}}]`. Test `commands_arrive_as_event` → `AgentEvent::Commands` with 2 items.
- [x] **Step 2:** Run them; they FAIL.
- [x] **Step 3:** Implement. Unknown fields in the command JSON are ignored.
- [x] **Step 4:** All `-p zeus-agent` tests and clippy pass.
- [x] **Step 5: Commit.** `feat(agent): versión de Claude Code y del conector, comandos / del agente`

### Task 2: chat model: errors with a fix, commands

**Files:** `crates/zeus-app/src/model/chat.rs`, `tests/chat.rs`; locales.

**Interfaces:**
```rust
pub enum FixAction { UpdateClaude, Login, Retry, UpdateAdapter, InstallClaude }
pub fn classify_error(text: &str) -> Option<(&'static str /* locale key */, FixAction)>;
// Item::Notice gains an optional action: Item::Notice(key, arg, Option<FixAction>)  (update the view's match arms minimally)
pub struct Chat { …, pub commands: Vec<SlashCommand> }
```
Classification, case-insensitive, with the most specific match first:
- "authentication", "please run /login", "unauthorized", "401", "oauth" → `("ai.err_auth", Login)`.
- "model" together with ("not found", "not_found_error", "does not exist", "invalid model") → `("ai.err_model", UpdateClaude)`.
- "rate limit", "usage limit", "hit your limit", "429", "overloaded" → `("ai.err_limit", UpdateClaude)`. The text explains: "Llegaste al límite de uso, o tu Claude Code está desactualizado. Si en la terminal `claude` anda, tocá Actualizar." The user's own retry stays available.
- "ECONNREFUSED", "network", "fetch failed", "ETIMEDOUT", "ENOTFOUND" → `("ai.err_network", Retry)`.
- "unsupported", "protocol", "unknown method" → `("ai.err_adapter", UpdateAdapter)`.
- Anything else → None, which keeps today's generic `ai.turn_failed` notice.

`TurnEnded(Other(m))` and `Died(m)` push the classified notice (with its action and `m` as the arg) when there is a match; otherwise they push today's notice. `Commands(v)` replaces `chat.commands`.

- [x] **Step 1: Failing tests.**
  - `limit_error_offers_update`
  - `auth_wins_over_generic` (`"401 rate limit"` → Login)
  - `model_not_found_offers_update`
  - `network_offers_retry`
  - `unknown_error_has_no_action`
  - `commands_event_replaces_list`
  - `turn_failed_with_limit_has_action` (TurnEnded(Other("API Error: Rate limit reached")) → Notice with UpdateClaude)
- [x] **Step 2:** Run them; they FAIL. **Step 3:** Implement and add the locale keys. **Step 4:** Tests and clippy pass.
- [x] **Step 5: Commit.** `feat(chat): los errores conocidos traen su solución`

### Task 3: panel: install/update states, notice buttons, `/` popup

**Files:** `crates/zeus-app/src/ui/assistant.rs`, `assistant_card.rs` (existing styles only); locales.

**Interfaces:**
- `Setup` gains `NeedClaude { command: String }`.
- `pub fn set_claude_banner(&mut self, b: Option<ClaudeBanner>, cx)`, where `pub enum ClaudeBanner { Outdated { version: String }, AdapterOutdated { installed: String, pinned: String } }`.
- `AssistantEvent` gains `InstallClaude`, `UpdateClaude`, `UpdateAdapter`, `RunFix(FixAction)`.
- `pub fn slash_filter(commands: &[SlashCommand], typed: &str) -> Vec<usize>` (pure): prefix match on the name after `/`, case-insensitive; empty after `/` → all; no leading `/` → empty.

Look:
- **`NeedClaude`:** title "Instalá Claude Code", the line in mono, the button "Instalar en la terminal", a hint "Después iniciá sesión con `claude` y tocá Revisar de nuevo", and the button Revisar de nuevo.
- **Banner** at the top of the chat:
  - `Outdated`: "Tu Claude Code ({version}) está desactualizado" with the button "Actualizar";
  - `AdapterOutdated`: "Hay una versión nueva del conector" with the button "Actualizar conector".
- **Notices with an action** get a small button under the text ("Actualizar Claude Code", "Iniciar sesión", "Reintentar", "Actualizar conector", "Instalar Claude Code"), which emits `RunFix(action)`.
- **`/` popup:**
  - When the composer text starts with `/` and has no space yet, a list appears above the composer (at most 8 rows; `/name` in mono plus the description in `--muted`).
  - Up and Down move the highlight; Enter or Tab puts `/name ` into the box; Esc closes the list.
  - Commands come from `chat.commands`. If the agent sent none, there is no popup.
  - **Look like T3, the reference Juan sent** (a screenshot of T3's `/` menu):
    - a dark floating panel the width of the composer, with rows of `/name` in bold `--fg` followed by the description in `--muted` on the same line, truncated with "…";
    - the highlighted row has a slightly lighter background;
    - hovering (or highlighting) a row whose description was cut shows the full description in a tooltip card to the right;
    - commands whose name has a namespace (e.g. `skill:backend-development:…`) show the namespace part in `--dim`;
    - the list scrolls when it has more than 8 rows.

- [x] **Step 1: Failing tests.** `slash_filter` cases: `"/"` → all; `"/re"` → review; `"/RE"` → review; `"/x"` → none; `"hola"` → none; `"/compact more"` → none. Add a smoke test that the new keys exist in both languages.
- [x] **Step 2:** Run them; they FAIL. **Step 3:** Implement. **Step 4:** Tests, clippy and the release build pass.
- [x] **Step 5: Commit.** `feat(ui): instalar y actualizar Claude Code desde el panel, botones de solución y comandos /`

### Task 4: wiring

**Files:** `crates/zeus-app/src/ui/workspace/assistant_wiring.rs` (and `workspace.rs` only if needed).

Behavior:
- **`ensure_agent`**, all checks in the existing background closure:
  - `find_node()`;
  - `find_claude()`: if None, show `Setup::NeedClaude{ command: claude_install_line() }` and do not start the bundled-CLI fallback;
  - `adapter_installed`;
  - `claude_version` → banner `Outdated` when outdated;
  - `adapter_outdated` → banner `AdapterOutdated`.
  - Start the agent with `launch_command(…, find_claude())`.
- **Actions:**
  - `InstallClaude` / `RunFix(InstallClaude)`: `open_terminal` + `type_text(claude_install_line())`.
  - `UpdateClaude` / `RunFix(UpdateClaude)`: `open_terminal` + `type_text("claude update")`. The banner text adds "cuando termine, tocá Revisar de nuevo".
  - `RunFix(Login)`: the existing OpenLogin.
  - `RunFix(Retry)`: re-send the last user message if the agent is alive; otherwise Restart.
  - `UpdateAdapter` / `RunFix(UpdateAdapter)`: drop the agent, then run the same npm install as Install (pinned package), then `ensure_agent`.
  - "Revisar de nuevo" (`Retry`) calls `zeus_core::job::refresh_path()` before checking.
- **`AgentEvent::Commands`** is applied through `Chat::apply`; nothing extra.

- [x] **Step 1:** Implement. The pure parts are already tested in Tasks 1–3.
- [x] **Step 2:** Full suite, clippy and the release build pass. Then **one** real-adapter run: `cmd //c "script\\build.cmd test --release -p zeus-agent --test real_adapter -- --ignored --nocapture"`.
- [x] **Step 3: Commit.** `feat(2A.1): Claude Code siempre al día desde ZeusCode`
