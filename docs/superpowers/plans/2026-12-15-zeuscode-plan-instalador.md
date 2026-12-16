# ZeusCode: instalador y componentes (plan)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `ZeusCode-Setup-0.1.0.exe` (Inno Setup, per user, with download checkboxes), plus a Componentes panel in ZeusCode that detects Node, Git, arduino-cli and Claude Code and downloads the missing ones (verified by SHA-256). It ships as a GitHub release `v0.1.0`.

**Architecture:**
- Pure decisions live in `model/components.rs`: what each component is, where it goes, the PATH, the `--components` argument, and hash checks.
- Downloads use Windows' own `curl.exe` and `tar.exe` (no new HTTP or zip crates); they run in a background thread.
- ZeusCode adds `%LOCALAPPDATA%\ZeusCode\tools` dirs to **its own PATH**, after the user's entries. Everything it launches (node, git, bash, arduino-cli, the ACP adapter) then finds them.

**Spec:** `docs/superpowers/specs/2026-12-15-zeuscode-instalador-design.md`

## Global Constraints
- Pinned downloads, copied verbatim and verified on 2026-12-15:
  - Node.js `https://nodejs.org/dist/v26.15.0/node-v26.15.0-win-x64.zip`, sha256 `879421a4c4fc4c77a55c8e12ac1e1dadb3c4d4a52292d89d86a853468ba97f53`
  - Git `https://github.com/git-for-windows/git/releases/download/v2.56.1.windows.2/PortableGit-2.56.1.2-64-bit.7z.exe`, sha256 `61c3b2828a05e801c8b0f70abfd6df3d8af8c25dfd117d96aadb28f6f326f391`
  - arduino-cli `https://github.com/arduino/arduino-cli/releases/download/v1.6.0/arduino-cli_1.6.0_Windows_64bit.zip`, sha256 `2769b9b282ce597db9679d8ec14d726d57004ca4205ef4d7a795bf36b6cdc9d8`
- Nothing downloads without a click (or the installer's checkbox).
- A hash mismatch deletes the file and says so.
- The user's own tools come first in PATH.
- All network and disk work runs off the UI thread. Strings go through `t`/`tf` (es + en, plus the smoke test).
- Build and test only with `script\build.cmd` / `script\test.cmd`; clippy runs with `-D warnings`. No AI attribution.

## Review Focus
1. **A corrupt or tampered download is never used:** the test `bad_hash_is_rejected`.
2. **The user's Node or Git wins over ZeusCode's:** the test `tools_go_after_user_path`.
3. **Unknown or repeated names in `--components`:** the test `components_arg_ignores_unknown_and_repeats`.
4. **A cancelled or failed download leaves no half folder in `tools\`:** extraction goes to a temp dir and is renamed at the end (code read).
5. **Clicking twice on Descargar:** the second click is ignored while the first runs (code read).

---

### Task 1: model/components.rs (pure)
**Files:** create `crates/zeus-app/src/model/components.rs` (plus `mod.rs`) and `crates/zeus-app/tests/components.rs`. Add `sha2` to zeus-app (the version already in Cargo.lock).
**Produces:**
- `enum Component { Node, Git, Arduino, Claude }` with `ALL` and `fn id(self) -> &'static str` (`node`, `git`, `arduino`, `claude`).
- `struct Pinned { url, sha256, file }` and `fn pinned(c) -> Option<Pinned>`: `None` for Claude, which keeps its official install line.
- `fn tools_dir() -> PathBuf`: `%LOCALAPPDATA%\ZeusCode\tools`.
- `fn path_dirs(tools: &Path) -> Vec<PathBuf>`: `tools`, `tools\node`, `tools\git\cmd`, `tools\git\bin`, `tools\git\usr\bin`.
- `fn with_tools_path(current: &str, dirs: &[PathBuf]) -> String`: appends the missing dirs at the end; case-insensitive, no repeats.
- `fn parse_components_arg(args: &[String]) -> Option<Vec<Component>>`: `--components node,git`.
- `fn sha256_matches(path: &Path, hex: &str) -> io::Result<bool>`.
- `fn exe_name(c) -> &'static str`: `node.exe`, `git.exe`, `arduino-cli.exe`, `claude.exe`.

- [ ] Tests:
  - `tools_go_after_user_path` (the user's dirs stay first, ours are added once);
  - `components_arg_ignores_unknown_and_repeats`;
  - `bad_hash_is_rejected` and `good_hash_is_accepted` (on a temp file);
  - `pinned_urls_are_https_and_hashes_64_hex`.
- [ ] FAIL → implement → PASS → clippy → commit `feat: modelo de componentes (qué bajar, dónde y con qué hash)`.

### Task 2: detect, download and install (background)
**Files:** `crates/zeus-app/src/model/components.rs` (`detect`) and a new `crates/zeus-app/src/components_install.rs` (the install, which blocks).
**Produces:**
- `fn detect(c, path_var: &str, tools: &Path) -> Option<PathBuf>`: the first `exe_name` on PATH, then in `path_dirs`. Claude also uses `zeus_agent::setup::find_claude`.
- `pub fn install(c, tools: &Path, cancel: &AtomicBool, progress: &dyn Fn(u64)) -> Result<(), String>`:
  1. `curl.exe -L --fail -o <tmp>`; `progress` reports the bytes so far by polling the file size.
  2. Check the hash.
  3. Extract into `tools\.tmp-<id>`: Node with `tar -xf`, then move the inner `node-v…-win-x64` folder to `tools\node`; Git with `<exe> -y -o<dir>`; arduino-cli with `tar -xf`, then move `arduino-cli.exe` to `tools\`.
  4. Rename into place, and delete the temp files on any error.
- After arduino-cli: `arduino-cli core install arduino:avr` and the RP2040 core, through the existing `zeus_board` setup config (reuse its `--config-file` handling).
- At startup (`main.rs`), set `PATH = with_tools_path(PATH, path_dirs(tools_dir()))`; again after each install.
- [ ] Test `detect_prefers_path_then_tools` (temp dirs with fake exes).
- [ ] `#[ignore]` test `real_install_arduino_cli` (download, hash, `arduino-cli version` runs). Run it once by hand.
- [ ] Commit `feat: bajar e instalar componentes verificados`.

### Task 3: the Componentes panel and the `--components` argument
**Files:** a new `crates/zeus-app/src/ui/components_view.rs`; `ui/workspace.rs` (field, center arm, Ver menu and palette command); `main.rs` (argument); `ui/assistant.rs` (the NeedNode screen gets a **Descargar Node** button: `AssistantEvent::DownloadComponent(Component)`); locales.
- **One row per component:** name, ✓ path or ✗ "falta", and **Descargar** (or "Instalar en la terminal" for Claude). The row shows progress in MB and has Cancelar.
- **`zeuscode.exe --components node,git`** opens the panel and starts the missing ones, one at a time. Any other argument is still the folder.
- When an install ends: `zeus_core::job::refresh_path`, re-apply the tools PATH, re-detect; the Asistente runs `check_again` if Node was installed.
- [ ] Smoke keys. Full suite, clippy, release build, and a screenshot of the panel (no `-Keys`).
- [ ] Commit `feat(ui): panel Componentes y descarga desde el instalador`.

### Task 4: the installer and the release
**Files:** `installer/zeuscode.iss`, `script/installer.cmd`, `.gitignore` (`installer/Output/`).
- **Inno Setup:**
  - `PrivilegesRequired=lowest`, `DefaultDirName={localappdata}\Programs\ZeusCode`, `AppVersion` from `Cargo.toml` (passed with `/DAppVersion=`);
  - Spanish and English;
  - a Start menu icon plus an optional desktop icon;
  - `[Tasks]` checkboxes, all checked: node, git, arduino, claude;
  - `[Run]` launches `zeuscode.exe --components <checked list>` (built in `[Code]` from `WizardIsTaskSelected`) as `postinstall`.
- **`script\installer.cmd`:** release build, then `ISCC.exe` from `%LOCALAPPDATA%\Programs\Inno Setup 6`, producing `installer\Output\ZeusCode-Setup-<ver>.exe`.
- [ ] Build it. Install it on this PC to a test dir with `/SILENT /DIR=<scratch>`, check that the exe runs, and uninstall.
- [ ] `gh release create v0.1.0` with the Setup and notes in Spanish (what it is, the SmartScreen step, how to give feedback). It stays private until the repo is public.
- [ ] Commit `feat: instalador de Windows y release v0.1.0`.
