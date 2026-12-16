# ZeusCode Plan 2E — arreglos, buscar, paleta, nuevo proyecto, console.log en línea y Mapa

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship the six parts of the 2E design (A fixes, B search, C command palette, D new project, E inline server `console.log`, F optional folder Map with import-safe moves) on branch `plan-2e`.

**Architecture:** Pure, tested logic lives in model modules (`zeus-git`, `zeus-core`, `zeus-app/src/model/*`). The GPUI views in `zeus-app/src/ui/*` stay thin and call that logic off the UI thread (`cx.background_spawn` / threads). One command registry feeds the palette, the menu bar and the shortcuts.

**Tech Stack:** Rust, GPUI + gpui-component (`gpui_kit`, rev 8a76aa0: `InlayHintProvider`, `SearchPanel`, `Tree`/`ListItem`), alacritty_terminal, lsp-types, `ignore` + `regex` (new), `windows-sys` (Job Object, new), Node (`zeus-console.cjs` hook).

**Spec:** `docs/superpowers/specs/2026-12-14-zeuscode-2e-design.md`

## Global Constraints
- Build and test ONLY with `script\build.cmd` / `script\test.cmd`, from Git Bash as `cmd //c "script\\test.cmd ..."` (`test.cmd` always adds `--workspace`; use `script\\build.cmd test --release -p <crate> --test <name>` for one test file).
- Clippy clean: `cmd //c "script\\build.cmd clippy --release --workspace --tests -- -D warnings"`.
- Never block the UI thread with git, process, file-walk or LSP calls (H-75).
- Every visible string goes through `t`/`tf`, with keys appended at the end of `crates/zeus-core/locales/es.toml` and `en.toml` (flat keys).
- ZeusCode never reads, stores or logs tokens or passwords.
- ZeusCode must stay under 300 MB of RAM.
- Child processes stop with `taskkill /T` and from now on also live in a Job Object with `KILL_ON_JOB_CLOSE`.
- Never modify the user's project to make `console.log` work (anti-goal).
- Never move folders silently with broken imports; the Map always offers Cancel (the default) and Undo.
- Commits carry no AI attribution.

## Review Focus
1. **Search over a huge or binary repo** (`node_modules` not ignored by git, a 50 MB minified file): the UI must stay responsive; binaries and files over 1 MB are skipped, and results stop at 2000. → Task 3 test `skips_binary_and_big_files`.
2. **`console.log` with a multi-line object, or 10 000 logs per second**: inline text stays one line, at most 200 chars; the tailer must not grow without bounds (last value per line, counter). → Task 7 tests `formats_multiline_to_one_line`, `store_keeps_last_and_counts`.
3. **Undo after the user edited a moved file**: that file is not overwritten, and the rest is restored. → Task 9 test `undo_skips_changed_files`.
4. **Paths with spaces or accents** (`C:\Users\Juan Pérez\mis proyectos`), in `NODE_OPTIONS`, in search results and in Map moves. → Task 7 `node_options_quotes_spaces`; Task 9 `moves_folder_with_spaces`.
5. **The New Project generator fails halfway** (no network, name taken): ZeusCode does not open a half-made folder and shows the error. → Task 6 `outcome_opens_only_on_success`.

---

### Task 1: Git fixes (merge commits, renames, empty-folder init, gh hint)

**Files:**
- Modify: `crates/zeus-git/src/ops.rs` (`commit_detail`, `commit_file_diff`), `crates/zeus-git/src/log.rs` (`CommitFile`, `apply_name_status`), `crates/zeus-git/src/connect.rs` (`init_command`), `crates/zeus-app/src/ui/commit_view.rs` (pass `old_path`), `crates/zeus-app/src/ui/connect_card.rs` (call `init_command(root_is_empty)`)
- Locales: change `git.connect.login.no_gh` (add "Después de instalarlo, reiniciá ZeusCode." / "After installing it, restart ZeusCode."); add `git.connect.init.readme` ("La carpeta está vacía: creo un README.md para el primer commit").
- Test: `crates/zeus-git/tests/parse.rs`, `crates/zeus-git/tests/connect.rs`, `crates/zeus-git/tests/ops.rs` (or wherever the `commit_detail` FakeRunner tests live)

**Interfaces:**
- Produces: `CommitFile { path, old_path: Option<String>, status, added, removed }`; `commit_file_diff(runner, dir, hash, file: &CommitFile)`; `init_command(empty: bool) -> String`; `pub fn folder_is_empty(dir: &Path) -> bool` (ignores `.git`).

- [ ] **Step 1: Failing tests**
  - `rename_keeps_old_path`: `apply_name_status` on `"R100\told/a.ts\tnew/a.ts"` gives `path == "new/a.ts"`, `old_path == Some("old/a.ts")`.
  - `merge_detail_uses_first_parent`: a FakeRunner that matches only the args prefix `["show", "--diff-merges=first-parent"]` makes `commit_detail` return the files.
  - `rename_diff_passes_both_paths`: `commit_file_diff` with `old_path` runs `git show <hash> -M --root -- old/a.ts new/a.ts`.
  - `empty_init_creates_readme`: `init_command(true)` starts with `printf '# %s\n' "$(basename "$PWD")" > README.md && git init`; `init_command(false)` is unchanged.
- [ ] **Step 2: Run them.** `cmd //c "script\\build.cmd test --release -p zeus-git"`. Expected: the 4 new tests FAIL.
- [ ] **Step 3: Implement.** Add `--diff-merges=first-parent` to both `git show` calls in `commit_detail`; add `old_path`; add the pathspec pair; add `init_command(empty)` and `folder_is_empty`. The connect card passes `folder_is_empty(root)` and shows `git.connect.init.readme` when it is true.
- [ ] **Step 4: Run them.** Same command. Expected: PASS, and the other zeus-git tests are still green.
- [ ] **Step 5: Commit.** `fix(git): merges con archivos, diff de renombrados, init en carpeta vacía, aviso de reiniciar tras instalar gh`

### Task 2: Job Object, PATH refresh, flaky test

**Files:**
- Create: `crates/zeus-core/src/job.rs` (exported from `lib.rs`)
- Modify: `crates/zeus-core/Cargo.toml` (`windows-sys` with features `Win32_System_JobObjects`, `Win32_Foundation`, `Win32_System_Threading`, `Win32_System_Registry`)
- Modify every place that spawns a child: `zeus-app/src/ui/workspace.rs` (`spawn_output`, arduino-cli), `zeus-lsp/src/manager.rs` (`ProcessSpawner`), `zeus-terminal` (the PTY child pid), `zeus-core/src/runner.rs` (`SystemRunner`)
- Modify: `crates/zeus-app/src/ui/connect_card.rs` ("Revisar de nuevo" calls `refresh_path()` before `check`)
- Modify: `crates/zeus-terminal/tests/*` → `flood_does_not_block_writer` final wait 60 s → 180 s
- Test: `crates/zeus-core/tests/job.rs`

**Interfaces:**
- Produces: `pub fn adopt(pid: u32)` (assigns the process to one process-wide job created lazily with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`; it ignores errors and is a no-op off Windows); `pub fn merge_path(machine: &str, user: &str, current: &str) -> String`; `pub fn refresh_path()` (reads `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment\Path` and `HKCU\Environment\Path`, expands `%VAR%`, sets `PATH` to `merge_path(...)`).

- [ ] **Step 1: Failing tests**
  - `adopted_child_dies_with_job`: spawn `cmd /c ping -n 30 127.0.0.1 >NUL`, `adopt(pid)`, then call the test-only `job::close_for_test()`. Within 5 s the child's `try_wait()` is `Some`.
  - `merge_path_keeps_order_and_dedupes`: `merge_path("C:\\A;C:\\B", "C:\\B;C:\\U", "C:\\Z;c:\\a")` == `"C:\\A;C:\\B;C:\\U;C:\\Z"`. Machine first, then user, then current entries not seen yet, compared case-insensitively and ignoring a trailing `\`.
- [ ] **Step 2: Run.** `cmd //c "script\\build.cmd test --release -p zeus-core --test job"`. Expected: FAIL (no `job` module).
- [ ] **Step 3: Implement** `job.rs` and call `zeus_core::job::adopt(child.id())` right after each spawn listed above.
- [ ] **Step 4: Run.** Expected: PASS. Then run the full `cmd //c "script\\test.cmd"`. Expected: green.
- [ ] **Step 5: Commit.** `feat(core): Job Object para que no queden procesos huérfanos; PATH se relee al revisar gh`

### Task 3: Project search engine

**Files:**
- Create: `crates/zeus-app/src/model/search.rs` (add `pub mod search;`)
- Modify: `crates/zeus-app/Cargo.toml` (`ignore = "0.4"`, `regex = "1"`)
- Test: `crates/zeus-app/tests/search.rs`

**Interfaces:**
- Produces:
  - `pub struct SearchOpts { pub case: bool, pub word: bool, pub regex: bool }`;
  - `pub struct Hit { pub path: PathBuf, pub line: u32 /*1-based*/, pub text: String /*line, trimmed to 300 chars*/, pub ranges: Vec<Range<usize>> /*byte ranges in text*/ }`;
  - `pub const MAX_HITS: usize = 2000`;
  - `pub const SKIP_DIRS: &[&str] = &["node_modules", ".git", "target", ".next", "dist"]`;
  - `pub fn build_matcher(query: &str, opts: SearchOpts) -> Result<regex::Regex, String>`;
  - `pub fn search(root: &Path, query: &str, opts: SearchOpts, cancel: &AtomicBool) -> (Vec<Hit>, bool /*truncated*/)`.
  - It honors `.gitignore` through `ignore::WalkBuilder` plus `SKIP_DIRS`. It skips files over 1 MB and files whose first 8 KB contain a NUL. It stops when `cancel` is set.

- [ ] **Step 1: Failing tests** (temp dirs built with `tempfile`, already a dev-dependency, or with `std::env::temp_dir`)
  - `finds_with_line_numbers`;
  - `case_and_word_options` (`"Foo"` does not match `foo` when `case`; `word` stops `food` from matching `foo`);
  - `regex_option` and `bad_regex_is_error`;
  - `respects_gitignore_and_skip_dirs` (a file in `node_modules/` and an ignored `secret.txt` are not found);
  - `skips_binary_and_big_files`;
  - `truncates_at_max` (2001 matching lines → 2000 hits and `truncated == true`);
  - `cancel_stops_early`.
- [ ] **Step 2: Run.** `cmd //c "script\\build.cmd test --release -p zeus-app --test search"`. Expected: FAIL.
- [ ] **Step 3: Implement.** With `word`, wrap the pattern as `\b(?:…)\b`. Without `regex`, use `regex::escape`. Without `case`, use `(?i)`.
- [ ] **Step 4: Run.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(search): búsqueda en el proyecto (respeta .gitignore, corta en 2000)`

### Task 4: Search UI (Ctrl+F in the file, Ctrl+Shift+F in the project)

**Files:**
- Create: `crates/zeus-app/src/ui/search_panel.rs` (`ProjectSearch` view)
- Modify: `crates/zeus-app/src/ui/workspace.rs` (`LeftTab::Search`, the actions `FindInFile` (ctrl-f) and `FindInProject` (ctrl-shift-f), `open_file_at(path, line)`)
- Locales: `search.title`, `search.placeholder`, `search.case`, `search.word`, `search.regex`, `search.truncated` ("Mostrando las primeras 2000"), `search.none`, `search.count` ("{n} resultados en {files} archivos").

**Interfaces:**
- Consumes: Task 3 `search`, `SearchOpts`, `Hit`.
- Produces: `ProjectSearch::new(window, cx)`; `ProjectSearch::set_root(Option<PathBuf>)`; `ProjectSearchEvent::Open { path: PathBuf, line: u32 }`; `Workspace::open_file_at(&mut self, path, line, window, cx)` (opens the tab and moves the cursor to the start of `line`).

- [ ] **Step 1: Ctrl+F.** Turn on the editor's built-in search (`InputState` searchable option, or the `SearchPanel` toggle action of gpui-component) for code tabs. Check: build OK.
- [ ] **Step 2: Search view.** `InputEvent::Change` → 250 ms debounce (a generation counter) → `cx.background_spawn(search(...))` with a fresh `Arc<AtomicBool>`; the previous one is set to cancel. Results are grouped by file; each row shows `line:` and the text with its `ranges` highlighted. A click emits `Open`.
- [ ] **Step 3: Wire it.** Add the tab icon/button next to Files and Git; `FindInProject` focuses the input. Build: `cmd //c "script\\build.cmd clippy --release -p zeus-app -- -D warnings"`. Expected: clean.
- [ ] **Step 4: Commit.** `feat(ui): Ctrl+F en el archivo y pestaña Buscar en el proyecto`

### Task 5: Command registry + palette (Ctrl+Shift+P) + menu

**Files:**
- Create: `crates/zeus-app/src/model/commands.rs` (pure: ids, labels, shortcuts, fuzzy score)
- Create: `crates/zeus-app/src/ui/palette.rs` (modal-style overlay, top center)
- Modify: `workspace.rs` (`render_menu_bar` builds its entries from the registry; the `OpenPalette` action, ctrl-shift-p; a `run_command(id, window, cx)` dispatcher)
- Locales: `palette.placeholder`, `palette.none`, plus `cmd.*` labels for every entry below.
- Test: `crates/zeus-app/tests/commands.rs`

**Interfaces:**
- Produces:
  - `pub enum CommandId { OpenFolder, Save, CloseTab, Quit, ToggleTerminal, MaximizeBottom, ConnectGitHub, ImportSettings, FindInProject, NewProject, ToggleMap, ThemeLight, ThemeDark, Run, UndoMove }`;
  - `pub struct CommandSpec { pub id: CommandId, pub label_key: &'static str, pub shortcut: Option<&'static str> }`;
  - `pub fn all() -> &'static [CommandSpec]`;
  - `pub fn fuzzy_score(query: &str, label: &str) -> Option<i32>` (subsequence match, ignoring case and accents; higher for consecutive letters and word starts; `None` if it doesn't match);
  - `pub fn filter(query: &str, labels: &[(CommandId, String)]) -> Vec<CommandId>` (sorted by score, then by label).
  - `UndoMove` is listed only while an undo exists (the palette asks the workspace).

- [ ] **Step 1: Failing tests**
  - `every_command_has_both_locales` (each `label_key` exists in es and en);
  - `fuzzy_matches_subsequence` (`"cgh"` matches "Conectar con GitHub");
  - `fuzzy_ignores_accents` (`"busqueda"` matches "Búsqueda…");
  - `filter_ranks_word_starts_first` (`"term"` → ToggleTerminal before anything that only contains t…e…r…m);
  - `empty_query_returns_all_in_order`.
- [ ] **Step 2: Run.** `--test commands`. Expected: FAIL.
- [ ] **Step 3: Implement** `commands.rs`, then the palette view (input + list, ↑↓ Enter Esc) and `run_command`. The menu bar takes its labels and shortcuts from `all()`, and adds **Archivo → Nuevo proyecto…** and **Ver → Buscar en el proyecto / Mapa / Paleta de comandos**.
- [ ] **Step 4: Run** the tests (PASS) and clippy (clean).
- [ ] **Step 5: Commit.** `feat(ui): paleta de comandos y menú desde un solo registro`

### Task 6: New project (Next.js / React Vite)

**Files:**
- Create: `crates/zeus-app/src/model/new_project.rs` (pure)
- Create: `crates/zeus-app/src/ui/new_project.rs` (form view in the center, like the commit view)
- Modify: `workspace.rs` (`CommandId::NewProject` opens it; Crear runs it through `spawn_output` with `OutputKind::Process`; on exit 0, `open_folder(dir)`)
- Locales: `newp.*` (title, kind_next, kind_vite, name, parent, ts, tailwind, eslint, app_router, src_dir, command, create, cancel, need_node, busy ("Detené el programa que está corriendo para crear el proyecto"), invalid_name, exists, failed, done).
- Test: `crates/zeus-app/tests/new_project.rs`

**Interfaces:**
- Produces:
  - `pub enum Kind { Next, Vite }`;
  - `pub struct NewProject { pub kind: Kind, pub name: String, pub parent: PathBuf, pub ts: bool, pub tailwind: bool, pub eslint: bool, pub app_router: bool, pub src_dir: bool }`, with defaults ts/tailwind/eslint/app_router = true and src_dir = false;
  - `pub fn validate(p: &NewProject) -> Result<(), &'static str /*locale key*/>`;
  - `pub fn commands(p: &NewProject) -> Vec<String>`: the shell lines, shown to the user and run joined with ` && ` in `cmd /C`, from `parent`;
  - `pub fn should_open(exit_ok: bool, dir_exists: bool) -> bool`.

- [ ] **Step 1: Failing tests**
  - `next_command_matches_spec`: the defaults give exactly `npx --yes create-next-app@latest mi-app --ts --tailwind --eslint --app --no-src-dir --use-npm --import-alias "@/*" --yes`. Flipping the options gives `--js`, `--no-tailwind`, `--no-eslint`, `--no-app`, `--src-dir`.
  - `vite_ts_tailwind_commands`: `["npm create vite@latest mi-app -- --template react-ts", "cd mi-app", "npm install", "npm install tailwindcss @tailwindcss/vite"]`. Without ts, the template is `react`. Without Tailwind, the last line is gone.
  - `name_validation`: `"Mi App"`, `""`, `"-x"` and `"a/b"` → `Err("newp.invalid_name")`; `"mi-app2"` → Ok; an existing folder → `Err("newp.exists")`.
  - `outcome_opens_only_on_success`: `should_open(false, true) == false`, `should_open(true, false) == false`, `should_open(true, true) == true`.
- [ ] **Step 2: Run.** `--test new_project`. Expected: FAIL.
- [ ] **Step 3: Implement** the model. For Vite with Tailwind, after the commands succeed, write the minimum config: add `tailwindcss()` to `vite.config.*` plugins and `@import "tailwindcss";` at the top of `src/index.css`. This is a pure fn `vite_tailwind_patch(config: &str) -> String`, tested in `vite_config_gets_plugin`.
- [ ] **Step 4: Implement the form.** It shows the live `commands(...)` text. Crear is disabled when ▶ is running (`newp.busy`) or when `validate` fails. Without `node` on PATH, it shows `newp.need_node` with a link to https://nodejs.org (`cx.open_url`). Cancelar stops the output child.
- [ ] **Step 5: Run** the tests (PASS) and clippy (clean).
- [ ] **Step 6: Commit.** `feat: Nuevo proyecto Next.js o React (Vite) con las preguntas dentro de ZeusCode`

### Task 7: Inline console — hook and log model

**Files:**
- Create: `crates/zeus-app/src/model/console_log.rs` (pure)
- Create: `crates/zeus-app/assets/zeus-console.cjs` (embedded with `include_str!`, written to `%LOCALAPPDATA%\ZeusCode\tools\zeus-console.cjs` when its content differs)
- Test: `crates/zeus-app/tests/console_log.rs`, plus a node integration test `hook_reports_file_and_line` that is skipped if `node` is missing

**Interfaces:**
- Produces:
  - `pub fn hooked(script: Option<&str>) -> bool`: true for `None` (a file run) and for `dev`, `start` and `serve*`;
  - `pub fn node_options(existing: Option<&str>, hook: &Path) -> String`: `existing` + ` --enable-source-maps --require "<hook>"`, with the hook path quoted;
  - `pub enum Level { Log, Info, Warn, Error, Debug }`;
  - `pub struct LogLine { pub file: PathBuf, pub line: u32, pub level: Level, pub text: String }`;
  - `pub fn parse_ndjson(chunk: &str, root: &Path) -> Vec<LogLine>` (skips bad lines; normalizes `file` with `normalize_frame`);
  - `pub fn normalize_frame(path: &str, root: &Path) -> Option<PathBuf>`;
  - `pub struct LogStore` with `push(LogLine)`, `get(&Path, u32) -> Option<(&LogLine, u32 /*count*/)>`, `for_file(&Path) -> Vec<(u32, String /*display*/, Level)>`, `clear()` and `clear_line(&Path, u32)`. Display is `"// → " + text`, with `✖ ` for Error and `⚠ ` for Warn, and `" ×N"` when count > 1.
- Hook behavior (`zeus-console.cjs`):
  - It wraps `console.log`, `info`, `warn`, `error` and `debug`.
  - Text is `util.format(...args)` with newlines collapsed to `⏎`, cut to 200 chars plus `…`.
  - The frame is the first `new Error().stack` line that is not the hook, `node:internal` or `node_modules`.
  - It writes `{file,line,level,text}` + `\n` with `fs.appendFileSync(process.env.ZEUS_CONSOLE_FILE)`, inside try/catch, then calls the original.
  - It does nothing when `ZEUS_CONSOLE_FILE` is unset.

- [ ] **Step 1: Failing tests**
  - `hook_only_for_dev_start_serve_and_files`: `hooked(None)`, `hooked(Some("dev"))`, `hooked(Some("start"))` and `hooked(Some("serve:prod"))` are true; `build`, `test` and `lint` are false.
  - `node_options_quotes_spaces`: `node_options(Some("--max-old-space-size=4096"), Path::new("C:\\Users\\Juan Pérez\\z.cjs"))` == `--max-old-space-size=4096 --enable-source-maps --require "C:\Users\Juan Pérez\z.cjs"`.
  - `normalize_frame` cases (root `C:\p`):
    - `file:///C:/p/a.js` → `C:\p\a.js`;
    - `C:\p\src\x.ts` → itself;
    - `webpack-internal:///(rsc)/./app/page.tsx` → `C:\p\app\page.tsx`;
    - `[project]/app/page.tsx` → `C:\p\app\page.tsx`;
    - `node:internal/x` → None;
    - `C:\p\node_modules\x.js` → None.
  - `parse_ndjson_skips_bad_lines`.
  - `formats_multiline_to_one_line` (run through node).
  - `store_keeps_last_and_counts` (3 pushes on the same line → the last text with `×3`; 10 000 pushes across 10 lines → `for_file` has 10 entries).
  - `hook_reports_file_and_line`: it writes `a.js` with `console.log({x:1})` on line 2, runs `node` with the env from `node_options`, and reads the file. Expected: `{file ends with a.js, line: 2, level: "log", text: "{ x: 1 }"}`.
- [ ] **Step 2: Run.** `--test console_log`. Expected: FAIL.
- [ ] **Step 3: Implement** the model and the hook.
- [ ] **Step 4: Run.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(console): gancho de node y modelo de console.log en línea (sin tocar el proyecto)`

### Task 8: Inline console — live in the editor

**Files:**
- Create: `crates/zeus-app/src/ui/console_inline.rs` (`ConsoleInlays: InlayHintProvider` over `Rc<RefCell<LogStore>>` + the path of the active tab)
- Modify: `workspace.rs` (`run_node` gets the hook env when `hooked(script)`; it creates `%TEMP%\zeus-console-<pid>-<n>.ndjson`; a tailer thread reads new bytes every 100 ms into a channel; a 100 ms `cx.spawn` loop drains it into `LogStore` and notifies; the store is cleared on ▶; on an edit, `clear_line` runs for the edited lines)

**Interfaces:**
- Consumes: Task 7 `hooked`, `node_options`, `parse_ndjson`, `LogStore`.
- Produces: `pub fn tail(path: PathBuf, stop: Arc<AtomicBool>) -> Receiver<String>`, in `model/console_log.rs` so it can be tested: `tail_reads_appended_chunks`.

- [ ] **Step 1: Failing test** `tail_reads_appended_chunks`: append two chunks 150 ms apart; within 1 s the receiver yields both, in order. Setting `stop` ends the thread.
- [ ] **Step 2: Run.** Expected: FAIL. **Step 3: implement `tail`.** **Step 4: run.** Expected: PASS.
- [ ] **Step 5: Wire the UI.** Register `ConsoleInlays` on the code editors (next to the existing LSP providers). Hints show muted; Error uses the theme's danger color if the API allows it, otherwise the `✖` prefix does the job. Hints stay after Stop and are cleared on the next ▶. Clippy clean.
- [ ] **Step 6: Commit.** `feat(console): console.log en vivo al lado de la línea (node, tsx y next dev)`

### Task 9: Map — model (folder tree, move plan, apply, undo)

**Files:**
- Create: `crates/zeus-app/src/model/map.rs`
- Test: `crates/zeus-app/tests/map.rs`

**Interfaces:**
- Produces:
  - `pub struct FolderNode { pub path: PathBuf, pub name: String, pub files: usize, pub children: Vec<FolderNode> }`;
  - `pub fn folder_tree(root: &Path) -> FolderNode` (skips `search::SKIP_DIRS` and `.gitignore`d folders; `files` counts direct files);
  - `pub fn can_move(src: &Path, dest_parent: &Path) -> Result<PathBuf /*new path*/, &'static str /*map.into_itself | map.exists | map.same*/>`;
  - `pub struct FileEdit { pub path: PathBuf, pub new_text: String }`;
  - `pub fn workspace_edit_to_files(edit: &serde_json::Value, read: impl Fn(&Path) -> Option<String>) -> Vec<FileEdit>` (applies the LSP `changes`/`documentChanges` text edits, UTF-16 positions);
  - `pub fn include_edits(root: &Path, src: &Path, dest: &Path) -> Vec<FileEdit>` (rewrites relative `#include "…"` in `.ino/.h/.hpp/.c/.cpp` inside and outside the moved folder);
  - `pub struct MovePlan { pub src: PathBuf, pub dest: PathBuf, pub edits: Vec<FileEdit>, pub unchecked: Vec<String> /*why imports could not be computed*/ }`;
  - `pub struct UndoRecord { pub src: PathBuf, pub dest: PathBuf, pub before: Vec<(PathBuf, String)>, pub after: Vec<(PathBuf, String)> }`;
  - `pub fn apply(plan: &MovePlan) -> std::io::Result<UndoRecord>` (writes the edits, then renames; if the rename fails, it restores the edits);
  - `pub fn undo(rec: &UndoRecord) -> std::io::Result<Vec<PathBuf> /*skipped because changed*/>` (renames back; restores `before` only where the current content == `after`; paths are re-based when a file sits under the moved folder).

- [ ] **Step 1: Failing tests**
  - `tree_counts_and_skips`;
  - `cannot_move_into_itself` / `cannot_overwrite` / `same_parent_is_noop_error`;
  - `workspace_edit_applies_utf16_ranges` (a line with `ñ` and an emoji before the import);
  - `include_paths_rewritten` (`#include "../lib/motor.h"` updated after moving `lib` → `src/lib`);
  - `apply_then_undo_restores`;
  - `undo_skips_changed_files` (edit one touched file after apply → it is returned in skipped and keeps the user's text);
  - `moves_folder_with_spaces` (`mis cosas` → `src/mis cosas`).
- [ ] **Step 2: Run.** `--test map`. Expected: FAIL.
- [ ] **Step 3: Implement.** Expected after: PASS.
- [ ] **Step 4: Commit.** `feat(map): árbol de carpetas, plan de movimiento con imports, aplicar y deshacer`

### Task 10: Map — UI (optional view, drag, confirm, undo)

**Files:**
- Create: `crates/zeus-app/src/ui/map_view.rs`
- Modify: `crates/zeus-app/src/model/settings.rs` (`#[serde(default)] pub left_view: LeftView` with `enum LeftView { #[default] Files, Map }`), `workspace.rs` (the Files tab header button **Ver mapa / Ver archivos**; `CommandId::ToggleMap`; `CommandId::UndoMove`), `ui/lsp_bridge.rs` (`pub fn will_rename(&self, root: &Path, old: &Path, new: &Path, timeout: Duration) -> Result<serde_json::Value, String>`; it sends `workspace/willRenameFiles` to the TS client for `root`, starting it if needed and waiting up to 10 s; `Err` if it is missing or doesn't support the request)
- Locales: `map.show`, `map.files`, `map.plan` ("Voy a mover {src} a {dest} y actualizar {n} archivos"), `map.move`, `map.move_unchecked` ("Mover sin actualizar imports"), `map.unchecked_warn`, `map.cancel`, `map.undo`, `map.undo_skipped` ("No toqué estos archivos porque cambiaron: {list}"), `map.into_itself`, `map.exists`, `map.same`, `map.unsaved` ("Guardé los archivos abiertos antes de mover").
- Test: `crates/zeus-app/tests/settings.rs` → `left_view_roundtrips_and_defaults_to_files`.

**Interfaces:**
- Consumes: Task 9 everything; Task 5 `CommandId::{ToggleMap, UndoMove}`; Task 3 `SKIP_DIRS`.

- [ ] **Step 1: Failing test** `left_view_roundtrips_and_defaults_to_files` (an old settings.toml without the key → `Files`). Run it (FAIL), implement, run it (PASS).
- [ ] **Step 2: Map view.**
  - `folder_tree` is built in the background and drawn as an indented tree with expand arrows and `(n)` counts.
  - Rows are draggable (`on_drag` with a `DraggedFolder(PathBuf)` payload, `on_drop` on the rows).
  - On drop: `can_move` (error → notification). Save the dirty tabs (`map.unsaved`). In the background, get `will_rename` for JS/TS, plus `include_edits`; an LSP `Err` goes into `unchecked`.
  - Show the confirm card: the file list, then **Cancelar** (focused, default) and **Mover**, or **Mover sin actualizar imports** in red when `unchecked` is not empty.
- [ ] **Step 3: Apply.**
  - Run `apply` in the background.
  - Refresh Files, Map and Git. Re-point open tabs under the moved folder to their new paths.
  - Keep `last_undo: Option<UndoRecord>` until the next move. The notification has a **Deshacer** button for 30 s; `CommandId::UndoMove` works until the next move.
  - On undo, report the skipped files with `map.undo_skipped`.
- [ ] **Step 4: Toggle.** The Files header button and `ToggleMap` switch `left_view` and save it. Clippy clean, full suite green: `cmd //c "script\\test.cmd"`.
- [ ] **Step 5: Commit.** `feat(map): vista Mapa opcional, mover carpetas arrastrando con imports y Deshacer`
