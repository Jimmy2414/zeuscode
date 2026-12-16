# ZeusCode — Plan 1: Spike 0 + núcleo de la etapa 1

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** validar que gpui-component sirve como base del editor (Spike 0, punto de decisión) y construir, con tests, el núcleo sin interfaz de la etapa 1: placas Arduino/Pico, compilación con errores por línea, subida con reintento "Old Bootloader", servidores de lenguaje con arranque y cierre automático, estado de Git e i18n.

**Architecture:** workspace de Cargo con crates chicos por responsabilidad. Toda llamada a programas externos (`arduino-cli`, `git`, LSP) pasa por el trait `CommandRunner` de `zeus-core`, para testear con un runner falso sin hardware. La interfaz (GPUI) queda para el Plan 2 y solo consume los tipos de este plan.

**Tech Stack:** Rust stable (MSVC, Windows x64), `serde`/`serde_json`, `toml`, `thiserror`; GPUI + `gpui-component` (Longbridge) solo en el Spike 0 y en `zeus-app`.

**Spec:** `docs/superpowers/specs/2026-12-14-zeuscode-design.md`

**Planes siguientes (fuera de este plan):** Plan 2, interfaz de la etapa 1 (ventana, editor, terminal, panel Git, botón ▶, monitor serie). Plan 3, instalador por usuario + CH340. Plan 4, chats ACP + worktrees + diffs. Plan 5, modos y flujo de bug. Plan 6, worker.

## Global Constraints

- Plataforma: Windows 10/11 x64; toolchain Rust `stable-x86_64-pc-windows-msvc`.
- Licencia del proyecto: GPL-3.0 (archivo `LICENSE` en la raíz).
- Límite de RAM: < 300 MB el proceso ZeusCode; < 600 MB total con un sketch abierto.
- Servidores de lenguaje: arrancan al abrir un archivo de su lenguaje y se cierran tras **10 minutos** sin uso.
- Placas soportadas: `arduino:avr:uno`, `arduino:avr:nano`, `arduino:avr:nano:cpu=atmega328old`, `arduino:avr:mega`, `rp2040:rp2040:rpipico`.
- URL extra de placas para la Pico: `https://github.com/earlephilhower/arduino-pico/releases/download/global/package_rp2040_index.json`.
- CH340: `VID 0x1A86`, `PID 0x7523`.
- Configuración del usuario en `%APPDATA%\ZeusCode\`; preferencias por proyecto en `<proyecto>\.zeuscode\`.
- Interfaz en español, con i18n `es`/`en` desde el primer string; ningún texto visible queda fijo en el código.
- Commits sin trailers de co-autoría de IA.

## Review Focus

1. **Rutas con espacios y acentos** (`C:\Users\Juan Muñoz\OneDrive\Escritorio\mi sketch\`): compilar, parsear errores y abrir LSP tienen que funcionar igual. → test en Task 4.
2. **Carpeta del sketch con un nombre distinto al `.ino`** (regla de Arduino): mensaje claro en español, no el error crudo de `arduino-cli`. → test en Task 4.
3. **Ninguna placa conectada, o dos a la vez:** sin placa, "Conectá la placa"; con dos, se pide elegir y no se adivina. → test en Task 3.
4. **Salida con CRLF** de `arduino-cli`/`git` en Windows: el parseo no deja `\r` en los mensajes ni en las rutas. → tests en Tasks 4 y 8.
5. **Herramienta faltante** (`arduino-cli` o `git` no encontrados): error tipado `ToolMissing("arduino-cli")` con texto i18n, nunca un panic. → test en Task 2.

---

### Task 1: Toolchain y Spike 0 (punto de decisión)

**Files:**
- Create: `docs/spikes/2026-12-14-spike-0-gpui-component.md`
- Create (descartable, fuera del workspace): `~\zeuscode-spike\`

**Interfaces:**
- Consumes: nada.
- Produces: la decisión **A** (gpui-component), **B** (crate `editor` de Zed) o **C** (editor propio sobre GPUI), y el `git rev` fijo de gpui-component/gpui que usan el Plan 2 y la Task 9.

- [ ] **Step 1: Instalar el toolchain**

Run: `winget install Rustlang.Rustup` y luego `rustup default stable-x86_64-pc-windows-msvc`. Si `cl.exe` no está, `winget install Microsoft.VisualStudio.2022.BuildTools` con el workload "Desktop development with C++".
Expected: `rustc --version` y `cargo --version` responden.

- [ ] **Step 2: Compilar el ejemplo del editor**

Run: `git clone https://github.com/longbridge/gpui-component ~\zeuscode-spike`, anotar `git rev-parse HEAD`, y `cargo run --release --example editor`.
Expected: se abre la ventana del editor en Windows.

- [ ] **Step 3: Medir con un archivo grande**

Generar `big.ts` de 200 000 líneas (por ejemplo, 200 000 copias de `export const v123 = 123;`). Abrirlo y medir:
- tiempo de apertura;
- fluidez del scroll de punta a punta (más o menos de 60 fps a ojo);
- escritura al final del archivo;
- RAM del proceso (`Get-Process | Sort WS -desc`).

Repetir con un `.ino` chico para la RAM base.

- [ ] **Step 4: Probar el LSP**

Configurar el ejemplo con `typescript-language-server --stdio` sobre un archivo con un error de tipo.
Expected: el diagnóstico aparece en la línea correcta.

- [ ] **Step 5: Escribir el resultado y decidir**

En el `.md` del spike: rev usado, números medidos y decisión. Criterio para **A**:
- abre en menos de 3 s;
- el scroll y la escritura no se traban;
- RAM base menor a 200 MB;
- el LSP muestra el diagnóstico.

Si falla, **B** (repetir los pasos 2 a 4 con el crate `editor` de Zed); si B también falla, **C**. **Detener el plan y avisar a Juan con el resultado antes de la Task 9.** Las Tasks 2 a 8 no dependen de esta decisión.

- [ ] **Step 6: Commit** (después de la Task 2, que crea el repo)

```bash
git add docs/spikes/2026-12-14-spike-0-gpui-component.md
git commit -m "docs: resultado del spike 0 de gpui-component"
```

### Task 2: Workspace y `zeus-core` (runner de comandos, diagnósticos, i18n)

**Files:**
- Create: `Cargo.toml` (workspace, `resolver = "2"`, members `crates/*`), `LICENSE` (GPL-3.0), `.gitignore` (`/target`), `rust-toolchain.toml` (`channel = "stable"`)
- Create: `crates/zeus-core/src/lib.rs`, `src/runner.rs`, `src/diagnostic.rs`, `src/i18n.rs`, `locales/es.toml`, `locales/en.toml`
- Test: `crates/zeus-core/tests/core.rs`

**Interfaces:**
- Produces:
  - `pub struct CmdOutput { pub status: i32, pub stdout: String, pub stderr: String }`. Las salidas se normalizan: `\r\n` pasa a `\n`.
  - `pub trait CommandRunner: Send + Sync { fn run(&self, program: &str, args: &[String], cwd: Option<&Path>) -> Result<CmdOutput, ToolError>; }`
  - `pub struct SystemRunner { pub tool_dirs: Vec<PathBuf> }`: busca el programa primero en `tool_dirs` y después en el `PATH`.
  - `pub struct FakeRunner`: `FakeRunner::new()`, `.expect(program, args_prefix: &[&str], CmdOutput)`, `.calls() -> Vec<(String, Vec<String>)>`. Responde en orden FIFO por programa.
  - `#[derive(thiserror::Error)] pub enum ToolError { ToolMissing(String), Io(String) }`
  - `pub enum Severity { Error, Warning, Note }`; `pub struct Diagnostic { pub path: PathBuf, pub line: u32, pub column: u32, pub severity: Severity, pub message: String }` (línea y columna desde 1).
  - `pub enum Lang { Es, En }`; `pub fn t(lang: Lang, key: &str) -> String` (si falta la clave en `en`, cae a `es`; si falta en las dos, devuelve la clave). Los locales se embeben con `include_str!`.

- [ ] **Step 1: Inicializar el repo**

Run: `git init` en `~\zeuscode`; agregar el spec y los planes existentes.

- [ ] **Step 2: Escribir los tests que fallan**

```rust
#[test] fn missing_tool_is_typed_error() {
    let r = SystemRunner { tool_dirs: vec![] };
    let e = r.run("zeus-no-existe-xyz", &[], None).unwrap_err();
    assert!(matches!(e, ToolError::ToolMissing(ref n) if n == "zeus-no-existe-xyz"));
}
#[test] fn fake_runner_replays_in_order() { /* expect dos salidas de "git", run dos veces, assert stdout 1 y 2, calls().len()==2 */ }
#[test] fn crlf_is_normalized() { /* SystemRunner corre `cmd /C echo a&echo b` → stdout == "a\nb\n" */ }
#[test] fn i18n_falls_back() {
    assert_eq!(t(Lang::Es, "board.none"), "Conectá la placa por USB");
    assert_eq!(t(Lang::En, "board.none"), "Connect the board via USB");
    assert_eq!(t(Lang::En, "solo.es"), t(Lang::Es, "solo.es"));
    assert_eq!(t(Lang::Es, "no.existe"), "no.existe");
}
```

- [ ] **Step 3: Verificar que fallan**

Run: `cargo test -p zeus-core`
Expected: FAIL (no compila: tipos sin definir).

- [ ] **Step 4: Implementar los tipos de Interfaces**

`ToolMissing` sale cuando `std::process::Command::spawn` devuelve `ErrorKind::NotFound`. Las claves iniciales de los locales son `board.none`, `board.many`, `sketch.name_mismatch`, `tool.missing`, `upload.retry_old_bootloader` y `solo.es` (esta última solo en `es`, para el test).

- [ ] **Step 5: Verificar que pasan**

Run: `cargo test -p zeus-core` → PASS. Run: `cargo clippy --workspace -- -D warnings` → sin advertencias.

- [ ] **Step 6: Commit** — `feat(core): runner de comandos, diagnósticos e i18n`

### Task 3: `zeus-board` — detección de placas y puertos

**Files:**
- Create: `crates/zeus-board/src/lib.rs`, `src/detect.rs`
- Test: `crates/zeus-board/tests/detect.rs`, `tests/fixtures/board_list_*.json`

**Interfaces:**
- Consumes: `CommandRunner`, `CmdOutput`, `ToolError` (Task 2).
- Produces:
  - `pub struct DetectedPort { pub address: String, pub vid: Option<u16>, pub pid: Option<u16>, pub fqbn: Option<String>, pub board_name: Option<String> }`
  - `impl DetectedPort { pub fn is_ch340(&self) -> bool }`
  - `pub fn list_ports(runner: &dyn CommandRunner) -> Result<Vec<DetectedPort>, BoardError>`: corre `arduino-cli board list --format json` y devuelve solo los puertos con `protocol == "serial"`.
  - `pub enum PortChoice { None, One(DetectedPort), Many(Vec<DetectedPort>) }`; `pub fn choose_port(ports: Vec<DetectedPort>) -> PortChoice`
  - `pub fn default_fqbn(p: &DetectedPort) -> Option<String>`: el `fqbn` detectado; si es un CH340 sin `fqbn`, `"arduino:avr:nano"`.
  - `#[derive(thiserror::Error)] pub enum BoardError { Tool(#[from] ToolError), Parse(String), Compile(Vec<Diagnostic>), SketchNameMismatch { folder: String, ino: String }, Upload(String) }`

- [ ] **Step 1: Escribir los fixtures y los tests que fallan**

Fixtures con la forma de `arduino-cli` 1.x: `{"detected_ports":[{"matching_boards":[{"name":"Arduino Uno","fqbn":"arduino:avr:uno"}],"port":{"address":"COM3","protocol":"serial","properties":{"vid":"0x2341","pid":"0x0043"}}}]}`. Uno de un CH340 sin `matching_boards` (`COM6`, `0x1A86`/`0x7523`), uno vacío (`{"detected_ports":[]}`) y uno con dos placas.

```rust
#[test] fn parses_uno() { /* address=="COM3", vid==Some(0x2341), fqbn==Some("arduino:avr:uno") */ }
#[test] fn ch340_clone_defaults_to_nano() { /* is_ch340() && default_fqbn==Some("arduino:avr:nano") */ }
#[test] fn no_board_is_none() { assert!(matches!(choose_port(vec![]), PortChoice::None)); }
#[test] fn two_boards_ask_user() { /* fixture de dos → PortChoice::Many con len 2 */ }
```

- [ ] **Step 2: Verificar que fallan** — `cargo test -p zeus-board` → FAIL.
- [ ] **Step 3: Implementar** `list_ports`, `choose_port`, `default_fqbn` e `is_ch340` (vid y pid parseados de hexadecimal `"0x1A86"` sin distinguir mayúsculas).
- [ ] **Step 4: Verificar que pasan** — `cargo test -p zeus-board` → PASS.
- [ ] **Step 5: Commit** — `feat(board): detección de placas y puertos`

### Task 4: `zeus-board` — compilar con errores por línea y compile_commands

**Files:**
- Create: `crates/zeus-board/src/compile.rs`, `src/gcc_errors.rs`
- Test: `crates/zeus-board/tests/compile.rs`

**Interfaces:**
- Consumes: `Diagnostic`, `Severity` (Task 2); `BoardError` (Task 3).
- Produces:
  - `pub fn parse_gcc_errors(stderr: &str) -> Vec<Diagnostic>`: líneas `ruta:línea:col: (error|warning|note): mensaje`. La ruta puede tener letra de unidad (`C:\…`), espacios y acentos: cortar desde la **derecha** en el patrón `:\d+:\d+: (error|warning|note): `.
  - `pub fn check_sketch_layout(sketch_dir: &Path) -> Result<PathBuf, BoardError>`: devuelve el `.ino` principal; `SketchNameMismatch` si ningún `.ino` se llama como la carpeta.
  - `pub fn build_dir(sketch_dir: &Path) -> PathBuf` = `<sketch>\.zeuscode\build`
  - `pub fn compile(runner: &dyn CommandRunner, sketch_dir: &Path, fqbn: &str) -> Result<(), BoardError>`: corre `arduino-cli compile --fqbn <fqbn> --build-path <build_dir> <sketch_dir>`; si `status != 0`, `Compile(parse_gcc_errors(stderr))`.
  - `pub fn generate_compile_db(runner: &dyn CommandRunner, sketch_dir: &Path, fqbn: &str) -> Result<PathBuf, BoardError>`: igual que `compile`, con `--only-compilation-database`; devuelve `<build_dir>\compile_commands.json`.

- [ ] **Step 1: Escribir los tests que fallan**

```rust
#[test] fn parses_error_with_spaces_and_accents() {
    let s = "C:\\Users\\Juan Muñoz\\OneDrive\\Escritorio\\mi sketch\\mi sketch.ino:13:5: error: expected ';' before '}' token\r\n";
    let d = &parse_gcc_errors(s)[0];
    assert_eq!(d.path, PathBuf::from("C:\\Users\\Juan Muñoz\\OneDrive\\Escritorio\\mi sketch\\mi sketch.ino"));
    assert_eq!((d.line, d.column), (13, 5));
    assert_eq!(d.severity, Severity::Error);
    assert_eq!(d.message, "expected ';' before '}' token"); // sin \r
}
#[test] fn ignores_non_diagnostic_lines() { /* "Sketch uses 924 bytes" → vec vacío */ }
#[test] fn sketch_name_mismatch() { /* tempdir "blink" con "otro.ino" → Err(SketchNameMismatch{folder:"blink", ino:"otro.ino"}) */ }
#[test] fn compile_failure_returns_diagnostics() { /* FakeRunner con status 1 y stderr de un error → Err(Compile(v)) con v.len()==1 */ }
#[test] fn compile_db_uses_flag() { /* FakeRunner: calls()[0].1 contiene "--only-compilation-database" y "--build-path" */ }
```

- [ ] **Step 2: Verificar que fallan** — `cargo test -p zeus-board compile` → FAIL.
- [ ] **Step 3: Implementar** las funciones de Interfaces (usar `tempfile` como dev-dependency).
- [ ] **Step 4: Verificar que pasan** — PASS.
- [ ] **Step 5: Commit** — `feat(board): compilación con errores por línea`

### Task 5: `zeus-board` — subida con reintento "Old Bootloader" y preferencia por proyecto

**Files:**
- Create: `crates/zeus-board/src/upload.rs`, `src/project_prefs.rs`
- Test: `crates/zeus-board/tests/upload.rs`

**Interfaces:**
- Consumes: `DetectedPort` (Task 3); `compile`, `build_dir` (Task 4).
- Produces:
  - `pub struct ProjectPrefs { pub fqbn: Option<String>, pub port: Option<String> }`, guardado como TOML en `<sketch>\.zeuscode\board.toml`; `ProjectPrefs::load(dir) -> ProjectPrefs` (por defecto si no existe) y `.save(dir) -> io::Result<()>`.
  - `pub enum UploadOutcome { Ok { fqbn: String }, OkAfterOldBootloader }`
  - `pub fn upload(runner: &dyn CommandRunner, sketch_dir: &Path, port: &DetectedPort, fqbn: &str) -> Result<UploadOutcome, BoardError>`: corre `arduino-cli upload -p <address> --fqbn <fqbn> --input-dir <build_dir> <sketch_dir>`. Si falla con `fqbn == "arduino:avr:nano"` y el stderr contiene `not in sync` o `stk500_recv()`, recompila y sube con `arduino:avr:nano:cpu=atmega328old`. Si eso funciona, guarda ese fqbn en `ProjectPrefs` y devuelve `OkAfterOldBootloader`.
  - `pub fn compile_and_upload(runner: &dyn CommandRunner, sketch_dir: &Path, port: &DetectedPort) -> Result<UploadOutcome, BoardError>`: fqbn = `ProjectPrefs.fqbn` o `default_fqbn(port)`. Este es el botón ▶.

- [ ] **Step 1: Escribir los tests que fallan**

```rust
#[test] fn nano_retries_with_old_bootloader_and_remembers() {
    // Fake: compile OK, upload status 1 stderr "avrdude: stk500_getsync() attempt 10 of 10: not in sync: resp=0x00",
    //       compile OK, upload OK
    // assert outcome == OkAfterOldBootloader
    // assert ProjectPrefs::load(dir).fqbn == Some("arduino:avr:nano:cpu=atmega328old")
}
#[test] fn uno_failure_does_not_retry() { /* fqbn uno + "not in sync" → Err(Upload(_)), calls de upload == 1 */ }
#[test] fn remembered_fqbn_is_used_first() { /* prefs con atmega328old → primer compile usa ese --fqbn */ }
```

- [ ] **Step 2: Verificar que fallan** — FAIL.
- [ ] **Step 3: Implementar** `upload`, `compile_and_upload` y `ProjectPrefs`.
- [ ] **Step 4: Verificar que pasan** — PASS.
- [ ] **Step 5: Commit** — `feat(board): subida con un click y reintento Old Bootloader`

### Task 6: `zeus-board` — preparar cores (AVR + Pico) y monitor serie

**Files:**
- Create: `crates/zeus-board/src/setup.rs`, `src/monitor.rs`
- Test: `crates/zeus-board/tests/setup.rs`

**Interfaces:**
- Consumes: `CommandRunner` (Task 2).
- Produces:
  - `pub const RP2040_INDEX_URL: &str` = la URL de Global Constraints.
  - `pub fn arduino_cli_config(data_dir: &Path) -> PathBuf` = `<data_dir>\arduino-cli.yaml`. `pub fn write_config(data_dir)` escribe `board_manager.additional_urls: [RP2040_INDEX_URL]` y `directories.data/downloads/user` dentro de `data_dir` (instalación por usuario, sin admin).
  - `pub fn ensure_cores(runner, data_dir) -> Result<(), BoardError>`: corre `core list --format json`; por cada core que falte entre `arduino:avr` y `rp2040:rp2040`, corre `core update-index` y `core install <core>`. Todos los comandos llevan `--config-file <arduino_cli_config>`.
  - `pub fn monitor_command(port: &str, baud: u32) -> Vec<String>` = `["monitor","-p",port,"--config",&format!("baudrate={baud}")]`. El proceso largo lo maneja la interfaz (Plan 2).

- [ ] **Step 1: Escribir los tests que fallan**

```rust
#[test] fn installs_only_missing_cores() { /* core list devuelve solo arduino:avr → hay un "core install rp2040:rp2040" y ningún "core install arduino:avr" */ }
#[test] fn every_call_uses_config_file() { /* todos los calls() contienen "--config-file" */ }
#[test] fn config_has_pico_url_and_user_dirs() { /* yaml escrito contiene RP2040_INDEX_URL y data_dir */ }
#[test] fn monitor_args() { assert_eq!(monitor_command("COM6", 9600)[3..], ["--config".to_string(), "baudrate=9600".into()]); }
```

- [ ] **Step 2: Verificar que fallan** — FAIL.
- [ ] **Step 3: Implementar.** El JSON de `core list` en 1.x es `{"platforms":[{"id":"arduino:avr",…}]}`.
- [ ] **Step 4: Verificar que pasan** — PASS.
- [ ] **Step 5: Prueba real con hardware** (manual, con el Nano clon en COM6): un binario de ejemplo `cargo run -p zeus-board --example blink -- <ruta Blink>` corre `ensure_cores` + `compile_and_upload`. Expected: el LED parpadea; anotar si hizo falta Old Bootloader.
- [ ] **Step 6: Commit** — `feat(board): cores AVR/Pico y monitor serie`

### Task 7: `zeus-lsp` — gestor de servidores de lenguaje (arranque al abrir, cierre a los 10 min)

**Files:**
- Create: `crates/zeus-lsp/src/lib.rs`, `src/manager.rs`, `src/specs.rs`
- Test: `crates/zeus-lsp/tests/manager.rs`

**Interfaces:**
- Consumes: `Lang`/rutas de herramientas (Task 2); `build_dir` (Task 4).
- Produces:
  - `#[derive(Clone, Copy, PartialEq, Eq, Hash)] pub enum LanguageId { Arduino, JavaScript, TypeScript }`; `pub fn language_for(path: &Path) -> Option<LanguageId>` (`.ino` `.cpp` `.h` → Arduino; `.js` `.mjs` `.cjs` `.jsx` → JavaScript; `.ts` `.tsx` → TypeScript).
  - `pub struct ServerSpec { pub program: String, pub args: Vec<String> }`; `pub fn spec_for(lang: LanguageId, project_dir: &Path) -> ServerSpec`. Arduino: `clangd --compile-commands-dir=<build_dir>`. JS y TS comparten `typescript-language-server --stdio`.
  - `pub trait Clock { fn now(&self) -> Instant; }`; `pub trait Spawner { fn spawn(&mut self, spec: &ServerSpec) -> u32; fn kill(&mut self, id: u32); }`
  - `pub struct LspManager<C: Clock, S: Spawner>`; `new(clock, spawner, idle: Duration)`; `on_file_opened(&mut self, path, project_dir) -> Option<u32>` (devuelve el id del proceso, reusando si ya corre el del mismo `ServerSpec`); `touch(lang)`; `tick(&mut self)` (mata los inactivos por más de `idle`); `running(&self) -> Vec<LanguageId>`.
  - `pub const DEFAULT_IDLE: Duration = Duration::from_secs(600);`

- [ ] **Step 1: Escribir los tests que fallan**

```rust
#[test] fn nothing_starts_until_a_file_opens() { /* manager nuevo → running() vacío, spawner sin spawns */ }
#[test] fn js_and_ts_share_one_server() { /* abrir a.js y b.ts → 1 spawn */ }
#[test] fn idle_server_is_killed_after_10_min() { /* abrir .ino; avanzar clock 599 s; tick → vivo; 2 s más; tick → kill llamado, running() vacío */ }
#[test] fn touch_keeps_alive() { /* abrir; +500 s; touch; +500 s; tick → vivo */ }
#[test] fn reopen_after_kill_respawns() { /* 2 spawns en total */ }
```

- [ ] **Step 2: Verificar que fallan** — FAIL.
- [ ] **Step 3: Implementar** con `FakeClock`/`FakeSpawner` en los tests y un `ProcessSpawner` real (sobre `std::process::Command` con stdio piped) para el Plan 2.
- [ ] **Step 4: Verificar que pasan** — PASS.
- [ ] **Step 5: Commit** — `feat(lsp): servidores de lenguaje bajo demanda con cierre por inactividad`

### Task 8: `zeus-git` — estado, activar historial y commit

**Files:**
- Create: `crates/zeus-git/src/lib.rs`, `src/status.rs`, `src/ops.rs`
- Test: `crates/zeus-git/tests/git.rs`

**Interfaces:**
- Consumes: `CommandRunner` (Task 2).
- Produces:
  - `pub enum FileState { Modified, Added, Deleted, Renamed { from: String }, Untracked, Conflicted }`; `pub struct FileChange { pub path: String, pub staged: bool, pub state: FileState }`
  - `pub struct RepoStatus { pub branch: Option<String>, pub ahead: u32, pub behind: u32, pub changes: Vec<FileChange> }`
  - `pub fn parse_status_v2(out: &str) -> RepoStatus`: salida de `git status --porcelain=v2 --branch`.
  - `pub fn is_repo(runner, dir) -> bool` (`git rev-parse --is-inside-work-tree`).
  - `pub fn activate_history(runner, dir) -> Result<(), GitError>`: `git init`, `git add -A` y `git commit -m "Inicio del historial (ZeusCode)"`. Si falta `user.name` o `user.email`, `Err(GitError::IdentityMissing)` antes del commit (la interfaz se los pide al usuario).
  - `pub fn status(runner, dir)`, `stage(runner, dir, paths)`, `commit(runner, dir, msg)`, `push(runner, dir)`, `pull(runner, dir)`.
  - `#[derive(thiserror::Error)] pub enum GitError { Tool(#[from] ToolError), IdentityMissing, Failed(String) }`

- [ ] **Step 1: Escribir los tests que fallan**

```rust
#[test] fn parses_branch_and_ahead_behind() { /* "# branch.head main\n# branch.ab +2 -1\n" → Some("main"), 2, 1 */ }
#[test] fn parses_changes_crlf_and_spaces() {
    // "1 .M N... 100644 100644 100644 abc abc src/mi archivo.ts\r\n? nuevo.ino\r\nu UU N... ... conflicto.ts\r\n2 R. N... ... R100 nuevo.ts\told.ts\r\n"
    // → 4 cambios; el primero: path "src/mi archivo.ts", Modified, staged=false; Untracked; Conflicted; Renamed{from:"old.ts"}
}
#[test] fn activate_history_requires_identity() { /* Fake: config user.name status 1 → Err(IdentityMissing), sin calls de "commit" */ }
#[test] fn real_repo_roundtrip() { /* con git real en tempdir: is_repo false → activate_history (identidad local) → is_repo true, status sin cambios */ }
```

- [ ] **Step 2: Verificar que fallan** — FAIL.
- [ ] **Step 3: Implementar** (los campos de porcelain v2 separados por espacio; en las líneas `1`, `2` y `u` el path es el último campo, que **puede tener espacios**: tomar el resto de la línea después del N-ésimo campo).
- [ ] **Step 4: Verificar que pasan** — PASS.
- [ ] **Step 5: Commit** — `feat(git): estado, activar historial y commit`

### Task 9: `zeus-app` — ventana mínima sobre la base elegida en el Spike 0

> Solo si el Spike 0 dio **A**. Con **B** o **C**, esta task se reescribe en el Plan 2 con la base que corresponda.

**Files:**
- Create: `crates/zeus-app/Cargo.toml` (gpui + gpui-component fijados al `git rev` del spike), `crates/zeus-app/src/main.rs`
- Test: `crates/zeus-app/tests/smoke.rs`

**Interfaces:**
- Consumes: `t`, `Lang` (Task 2); `list_ports`, `choose_port` (Task 3); `language_for` (Task 7).
- Produces: `pub fn window_title(lang: Lang) -> String` (`"ZeusCode"` + versión) y una ventana que abre una carpeta pasada por argumento, muestra el primer `.ino` en el editor de gpui-component y en la barra inferior el texto de `choose_port` (`board.none` / nombre + puerto / `board.many`).

- [ ] **Step 1: Escribir el test que falla** — `assert!(window_title(Lang::Es).starts_with("ZeusCode"))` y `bottom_bar_text(PortChoice::None, Lang::Es) == "Conectá la placa por USB"`.
- [ ] **Step 2: Verificar que falla** — FAIL.
- [ ] **Step 3: Implementar** `window_title`, `bottom_bar_text(choice: PortChoice, lang: Lang) -> String` y `main`.
- [ ] **Step 4: Verificar** — `cargo test -p zeus-app` → PASS. `cargo run -p zeus-app --release -- <carpeta Blink>` abre la ventana con el sketch y la barra. RAM del proceso menor a 300 MB (anotar el número).
- [ ] **Step 5: Commit** — `feat(app): ventana mínima de ZeusCode`

---

## Hecho (Plan 1)

- `cargo test --workspace` y `cargo clippy --workspace -- -D warnings` sin errores.
- El Spike 0 está documentado y tiene decisión.
- El Blink subió al Nano clon real con `compile_and_upload` (Task 6, paso 5).
