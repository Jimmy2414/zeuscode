# ZeusCode — la interfaz como en la página

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make ZeusCode look and behave like the editor mockup on Juan's product page: the colors, the code, and the layout of every part (tabs, left panel, tree, editor, assistant, status bar, bottom panel).

**Why:** Juan said: "veo la interfaz media chota todavía… no solo los colores sino también el código y la interfaz en sí, cómo se muestra" and "hacelo todo como en la página". He waived the design questions; the page is the design (H-80).

**Design source (binding):**
- `~\zeuscode-web\index.html`, the `.mock` block (markup around lines 315–356, CSS around lines 13–15 and 60–95).
- Reference image: `docs/ui-ref/pagina-mock.png`.

**Architecture:**
- **Colors and syntax:** a bundled theme "ZeusCode" (JSON, same format as `assets/themes/*.json`) carries them. It becomes the default when the user picked no theme.
- **Layout and shape:** the existing GPUI views get the page's structure and shapes. No new behavior. The other 21 themes keep working, because views read colors from `cx.theme()` and never hard-code the palette (except the few accent tints listed below).

**Branch:** `ui-pagina`, created from `etapa2a` after the 2-A fix wave is merged into it.

## Global Constraints
- Page tokens, verbatim:
  - `--bg:#05060a; --bg2:#0a0c13; --card:#0e111b; --card2:#121626; --line:#1c2133; --line2:#2a3150;`
  - `--fg:#f2f4fb; --muted:#9ba3be; --dim:#5f6786;`
  - `--y:#ffd23f; --y2:#ff9d00; --v:#8b5cf6; --c:#22d3ee; --g:#4ade80; --r:#f87171; --o:#f59e0b`
- Syntax colors, verbatim: keyword `#c792ea`, function `#82aaff`, number `#f78c6c`, comment `#4f5878`, string `#c3e88d`, type `#ffcb6b`. Line numbers `#323a55`.
- Diff lines:
  - added: background `rgba(74,222,128,.07)`, number in `--g`;
  - removed: background `rgba(248,113,113,.07)`, strike-through `rgba(248,113,113,.4)`, number in `--r`.
- Active list item: background `rgba(255,210,63,.08)`, text `--fg`, a 2 px yellow (`--y`) bar on the left (`inset 2px 0 0`).
- Section titles: 10.5 px, uppercase, letter-spacing .1em, `--dim`, bold, with an emoji (💬, 🌳, 🌿, 🔎, 📁).
- Status bar: mono font, 12 px, background `#080a10`, top border `--line`, text `--dim`.
  - The Run pill: background `--g`, text `#06260f`, bold, radius 6, sans font.
  - CPU/RAM: pushed to the right, in `--y`, with "⚡".
- Tab strip (`.mtop`): background `#080a10`, bottom border `--line`, three 11 px dots `#262c40` on the left.
  - Inactive tabs: text `--dim`.
  - Active tab: background `--bg2` (the editor background), text `--fg`, radius `6 6 0 0`, so it merges with the editor.
- Assistant:
  - avatar: 22 px, radius 6, gradient `--v` → `--c`, "AI" in white bold;
  - bubbles: `--card` background, `--line` border, radius 10, padding 10×12, text `--muted`, bold text in `--fg`;
  - Aceptar: background `rgba(74,222,128,.12)`, text `--g`, border `rgba(74,222,128,.25)`;
  - Rechazar: background `rgba(255,255,255,.03)`, text `--muted`, border `--line`.
- Fonts: sans for the UI, mono for the code and the status bar.
- Every visible string goes through `t`/`tf`; new keys go at the end of `crates/zeus-core/locales/{es,en}.toml`.
- Build and test only with `script\build.cmd` / `script\test.cmd`. Clippy must pass with `-D warnings`. Never block the UI thread.
- Changes stay inside the views and the theme. No behavior changes, and the existing tests stay green.
- **Visual check is required in every task:**
  - Run `powershell -ExecutionPolicy Bypass -File script\shot.ps1 -Out <scratch>\<task>.png -Folder ~\zeuscode` after `script\build.cmd build --release`.
  - Read the PNG and compare it with `docs/ui-ref/pagina-mock.png`.
  - Put the PNG path in the report.
  - `shot.ps1` closes only the instance it opened.
- No AI attribution in commits.

## Review Focus
1. **Light themes and the other 20 dark themes still read well.** Views take colors from the theme, not from page hex values (only the accent tints above are fixed). → Each task's reviewer checks for hard-coded hex values outside the theme JSON and the listed tints.
2. **Long names** (a 60-character file name, a branch name, a chat title) are truncated with an ellipsis and never push the layout. → Task 2 visual check with a long-named file open.
3. **Many tabs** (15 open files): the tab strip scrolls horizontally or truncates and never wraps. → Task 2.
4. **Small window** (1024×700): the left panel, editor and assistant stay usable. → Task 2 visual check with the window restored to a small size, if feasible.
5. **The settings theme choice is respected:** a user who picked "Tokyo Night" keeps it; only `theme = None` gets "ZeusCode". → Task 1 test.

---

### Task 1: Theme "ZeusCode" (colors + code), default when none is chosen

**Files:**
- Create: `assets/themes/zeuscode.json`, a dark theme named "ZeusCode" in the same schema as `tokyonight.json`.
- Modify: `crates/zeus-app/src/ui/themes.rs` (include it first), `crates/zeus-app/src/ui/theme.rs` (`apply`: when `settings.theme` is None and the appearance is Dark or System-dark, apply "ZeusCode").
- Test: `crates/zeus-app/tests/settings.rs` or a new `tests/theme.rs`.

Theme values:
- `background` `#0a0c13` (bg2).
- `title_bar.background` and `secondary.background` `#080a10`.
- `panel.background` and `popover.background` `#0e111b`.
- `border` `#1c2133`; `window_border` `#2a3150`.
- `foreground` `#f2f4fb`; `muted.foreground` `#5f6786`; `secondary.foreground` `#9ba3be`.
- `primary.background` `#ffd23f`, `primary.foreground` `#0b0b0b`.
- `list.active.background` `#ffd23f14`, `list.active.border` `#ffd23f`.
- `accent.background` `#121626`; `ring` `#ffd23f`.
- `base.yellow` `#ffd23f`, `base.green` `#4ade80`, `base.red` `#f87171`, `base.cyan` `#22d3ee`, `base.magenta` `#8b5cf6`, `base.blue` `#82aaff`.
- Scrollbar thumb `#2a3150`.
- `highlight`:
  - `editor.background` `#0a0c13`, `editor.foreground` `#f2f4fb`, `editor.line_number` `#323a55`, `editor.active_line_number` `#9ba3be`, `editor.active_line.background` `#0e111b`;
  - `created` / `success` `#4ade80`, `deleted` / `error` `#f87171`, `modified` / `warning` `#f59e0b`, `info` / `hint` `#22d3ee`;
  - syntax: keyword `#c792ea`, function `#82aaff`, number / boolean / constant `#f78c6c`, comment and comment.doc `#4f5878` italic, string `#c3e88d`, type / constructor / tag `#ffcb6b`, property / variable `#f2f4fb`, attribute `#c792ea`, string.escape `#89ddff`, punctuation `#89ddff`, title `#82aaff` weight 600.

- [x] **Step 1: Failing tests.**
  - `zeuscode_theme_parses_and_is_named`: `serde_json` parses `assets/themes/zeuscode.json`, and `themes[0].name == "ZeusCode"`, `mode == "dark"`, `highlight.syntax.keyword.color == "#c792ea"`.
  - `default_theme_name_when_none`: a pure helper `pub fn effective_theme(settings: &Settings, system_dark: bool) -> Option<&str>` returns `Some("ZeusCode")` for `theme: None` with Dark (or System + dark), and returns the user's theme when set.
- [x] **Step 2: Run them; they FAIL.**
- [x] **Step 3: Implement.** Add the theme JSON, then `effective_theme` (in `model/settings.rs` or `ui/theme.rs`), then use it in `apply`.
- [x] **Step 4: Tests and clippy pass. Visual check:** the editor shows the page's code colors and dark tones.
- [x] **Step 5: Commit.** `feat(ui): tema ZeusCode con los colores de la página, por defecto`

### Task 2: The shell: tab strip, left panel, tree

**Files:** `crates/zeus-app/src/ui/workspace.rs` (`render_tabs`, `render_left`, `render_tree`, the main layout). If the layout code grows, move the shell renderers into a new `crates/zeus-app/src/ui/workspace/shell.rs`.

Target (see `pagina-mock.png`):
- **Tab strip** above the editor, as in `.mtop`:
  - three dots on the left, then the tabs;
  - active tab = editor background, top radius, `--fg`; inactive tabs plain text in `--dim` with a hover tint;
  - the dirty marker "●" stays; a small "×" shows on hover/active tab and closes it (same as Ctrl+W);
  - long names are truncated;
  - with many tabs, the strip scrolls horizontally (ScrollHandle) and never wraps.
- **Left panel:**
  - Replace the three filled buttons with a header row of compact icon tabs (📁 Archivos, 🔎 Buscar, 🌿 Git). The active one is in `--fg` with a 2 px yellow underline; the others are in `--dim`. Keep the git count as a small yellow badge.
  - Under it, a section title in the page style ("📁 ARCHIVOS", "🔎 BUSCAR" or "🌿 GIT") with the project name in `--dim` on the right.
  - The "Ver mapa" button becomes a small ghost "🌳 Mapa" link in that title row.
- **Tree rows:**
  - 6×9 px padding, radius 7, text `--muted`; the selected or open file uses the active-item style (yellow tint plus the left bar);
  - folder chevrons ▸/▾ in `--dim`; file icons tinted by extension (ts/tsx `--c`, js `--y`, json `--o`, css `--v`, md `--muted`, ino/cpp `--g`), using the existing IconName set;
  - indent 14 px per level.
- Panel separators are 1 px `--line` (theme `border`).

- [x] **Step 1:** Build and take the BEFORE screenshot with `shot.ps1` (keep its path).
- [x] **Step 2:** Implement. No behavior change: clicks, Ctrl+W and the map toggle work as before.
- [x] **Step 3:** Run the tests, clippy and the release build, then take the AFTER screenshot. Compare it with `pagina-mock.png` and fix the differences you see. Also open about 15 files (or as many as the repo allows) and check the strip.
- [x] **Step 4: Commit.** `feat(ui): pestañas, panel izquierdo y árbol como en la página`

### Task 3: Status bar and bottom panel

**Files:** `workspace.rs` (`render_status`, `render_output`, the usage indicator), `ui/usage_panel.rs` if it draws the RAM text.

Target:
- **Status bar** as `.sbar`: mono 12 px, background `#080a10` (theme `title_bar.background` or `secondary`), a `--line` top border, gap 18 px.
  - Run button as a green pill ("▶ npm run dev" / "▶ Compilar y subir" …), `--g` background, `#06260f` bold text. Stop stays red (danger).
  - Then plain mono items in `--dim`: dev URL ("localhost:3000", clickable), the board/port, the language status ("TS · 0 errores" from the diagnostics count, red when > 0).
  - On the right: "⚡ CPU x% · RAM n MB" in `--y` (from the existing usage monitor; clicking opens the existing usage panel), the ✨ IA button and the theme picker as small ghost items.
- **Bottom panel header** (Salida / Terminal tabs and the buttons): the same compact tab style as the left header (text tabs with a yellow underline), background `#080a10`, and a `--line` border. The terminal and output body background becomes the editor background.

- [x] **Step 1:** Take the BEFORE screenshot.
- [x] **Step 2:** Implement; all existing actions (run, stop, port menu, baud, URL, usage panel, ✨ IA) keep working.
- [x] **Step 3:** Run the tests, clippy and the release build, then take the AFTER screenshot. Compare it with the page's `.sbar`.
- [x] **Step 4: Commit.** `feat(ui): barra de estado y panel de abajo como en la página`

### Task 4: Asistente panel

**Files:** `crates/zeus-app/src/ui/assistant.rs`, `assistant_card.rs`.

Target (`.assist` on the page):
- **Header:** the 22 px gradient avatar "AI" (violet → cyan), "Claude Code" in `--muted`, the phase after a "·", and ⏹ / ✕ as small ghost icons.
- **Assistant bubbles:** cards (`--card` background, `--line` border, radius 10, padding 10×12, `--muted` text, bold in `--fg`).
- **User bubbles:** right-aligned, background `rgba(255,210,63,.08)`, a 1 px `rgba(255,210,63,.25)` border, radius 10, `--fg` text.
- **Copy:** a small ghost icon button in the bubble's top right, shown on hover. It is no longer a text button in the bubble.
- **Tool rows:** compact, mono 12 px, in `--dim`, with status icons ⏳ ✓ ✖ in `--y` / `--g` / `--r`, and the chip "permitido por tu configuración de Claude" as a small pill.
- **Permission card:** a `--card` card with a 1 px yellow border at 40 % opacity.
  - The diff uses the editor's diff-line style (number column `#323a55`, add/del backgrounds as in the constraints, strike-through on removed lines, mono 12.5 px).
  - Buttons in a row filling the width (`.diffbar`): ✓ Aceptar with the green-soft style, Rechazar with the gray style (still the default and still on Esc), and Permitir siempre as a small link below.
- **Composer:**
  - a rounded `--card` box with a `--line2` border that turns yellow on focus, and the placeholder in `--dim`;
  - the 📎 chip as a small pill;
  - Send as a yellow round icon button (↑), which becomes ⏹ while busy.
- **Setup screens** (connect, login, node, no folder): centered cards in the same style, with the logo (`assets/logo.svg`, rendered with gpui `svg()` or `img()`) above the title.

- [x] **Step 1:** Take the BEFORE screenshot with the panel open (Ctrl+L can't be scripted; open it through settings or a temporary env flag only if needed, otherwise check by inspection and describe it).
- [x] **Step 2:** Implement. No change to what any button sends: the safety rules from Stage 2-A stay as they are (Aceptar only sends allow_once, and Rechazar is the default).
- [x] **Step 3:** Run the tests, clippy and the release build, then take the AFTER screenshot.
- [x] **Step 4: Commit.** `feat(ui): asistente como en la página`
