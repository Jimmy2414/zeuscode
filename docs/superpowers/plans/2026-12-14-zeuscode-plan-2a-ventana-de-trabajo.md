# ZeusCode — Plan 2A: ventana de trabajo (etapa 1)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** convertir la ventana mínima en la ventana de trabajo de la etapa 1: abrir una carpeta, árbol de archivos, pestañas con guardado, botón **▶ Compilar y subir** con selector de placa, errores de compilación marcados en el código y monitor serie.

**Architecture:** la lógica va en módulos sin GPUI dentro de `zeus-app/src/model/` (testeables con `cargo test`); `main.rs` y `src/ui/` solo dibujan y conectan. Los procesos largos (compilar, subir, monitor) corren con `cx.background_spawn` y vuelven a la UI con `update`. Todo comando externo sigue pasando por `CommandRunner`/`ArduinoCli` (Plan 1).

**Tech Stack:** Rust + `gpui-kit` (gpui-component, rev `8a76aa0874f3e4c43236b024b63a66df1a17d5da`): `EditorState`/`Editor`, `tree`/`TreeState`/`TreeItem`, `StatusBar`, `Button`, `select`, `notification`, `diagnostics_mut()`/`DiagnosticSet`.

**Spec:** `docs/superpowers/specs/2026-12-14-zeuscode-design.md` (secciones 6.1, 6.3 y 5.1).

**Planes siguientes:** 2B (cliente LSP real con clangd/TS + monitor de consumo), 2C (terminal Bash + panel Git), 3 (instalador con checkboxes).

## Global Constraints

- Windows 10/11 x64; build **solo** con `script\build.cmd` (Task 1), nunca desde Git Bash (H-66).
- RAM del proceso ZeusCode < 300 MB con un sketch abierto.
- Ningún texto visible fijo en el código: todo por `t`/`tf` con claves en `crates/zeus-core/locales/{es,en}.toml`.
- Todo `arduino-cli` pasa por `ArduinoCli` con data dir `%LOCALAPPDATA%\ZeusCode\board-data`.
- Los procesos hijos no abren ventanas de consola (`CREATE_NO_WINDOW`).
- Commits sin trailers de co-autoría de IA.

## Review Focus

1. **Archivo modificado y sin guardar al cerrar la pestaña o la ventana:** se pregunta antes de perder cambios. → test en Task 3.
2. **▶ mientras ya hay una compilación o subida en curso:** el botón queda deshabilitado; no se lanzan dos `arduino-cli` a la vez sobre el mismo puerto. → test en Task 5.
3. **Monitor serie abierto al subir:** el puerto está ocupado; el monitor se cierra solo antes de subir y se reabre después. → test en Task 6.
4. **Error en un archivo que no está abierto** (un `.h` de la carpeta): el click en el error abre ese archivo en la línea. → test en Task 4.
5. **Carpeta enorme** (`node_modules`, `.git`, `.zeuscode/build`): el árbol las oculta y no se cuelga. → test en Task 2.

---

### Task 1: Script de build, sin consolas y arreglos menores del Plan 1

**Files:**
- Create: `script/build.cmd`, `script/test.cmd`
- Modify: `crates/zeus-core/src/runner.rs`, `crates/zeus-lsp/src/manager.rs`, `crates/zeus-board/src/compile.rs`, `crates/zeus-app/src/main.rs` (`#![windows_subsystem = "windows"]` en release)
- Test: `crates/zeus-core/tests/core.rs`, `crates/zeus-board/tests/compile.rs`

**Interfaces:**
- Produces: `script\build.cmd [args de cargo]`: pone la carpeta de `vswhere` en el PATH, llama a `vcvars64.bat` (VS 18 Community; si no existe, VS 2022 BuildTools) y corre `cargo %*` con `CARGO_TARGET_DIR=%~dp0..\target`. `script\test.cmd` = `build.cmd test --release --workspace`.
- `SystemRunner::run` usa `CREATE_NO_WINDOW` (`std::os::windows::process::CommandExt::creation_flags(0x0800_0000)`) y devuelve `ToolError::Io("carpeta inexistente: …")` si `cwd` no es una carpeta (minor diferido del Plan 1).
- `check_sketch_layout` canonicaliza la ruta antes de leer el nombre de la carpeta (minor diferido: carpeta `.`).

- [ ] **Step 1: Escribir los tests que fallan**

```rust
#[test] fn missing_cwd_is_io_not_tool_missing() {
    let r = SystemRunner::default();
    let e = r.run("cmd", &["/C".into(), "echo".into()], Some(Path::new("C:/zeus-no-existe-xyz"))).unwrap_err();
    assert!(matches!(e, ToolError::Io(_)));
}
#[test] fn dot_folder_uses_real_name() { /* TempDir "blink" con blink.ino; set_current_dir; check_sketch_layout(Path::new(".")) → Ok(..ends_with("blink.ino")) */ }
```

- [ ] **Step 2: Verificar que fallan** — `script\test.cmd` → los 2 tests FAIL.
- [ ] **Step 3: Implementar** los cambios de Interfaces; `ProcessSpawner` también con `CREATE_NO_WINDOW`.
- [ ] **Step 4: Verificar** — `script\test.cmd` → todo PASS; `script\build.cmd build --release -p zeus-app` → `target\release\zeuscode.exe` abre **sin** ventana de consola detrás.
- [ ] **Step 5: Commit** — `build: script con vcvars, procesos sin consola y arreglos menores`

### Task 2: Modelo del árbol de archivos

**Files:**
- Create: `crates/zeus-app/src/model/mod.rs`, `src/model/files.rs`
- Test: `crates/zeus-app/tests/files.rs`

**Interfaces:**
- Produces:
  - `pub struct FileNode { pub path: PathBuf, pub name: String, pub is_dir: bool, pub children: Vec<FileNode> }`
  - `pub const HIDDEN: &[&str] = &[".git", ".zeuscode", "node_modules", "target", ".next", "dist"];`
  - `pub fn scan(root: &Path, max_entries: usize) -> Vec<FileNode>`: carpetas primero y después archivos, cada grupo ordenado por nombre sin distinguir mayúsculas; omite `HIDDEN`; corta al llegar a `max_entries` (por defecto `5000`) sin colgarse.
  - `pub fn project_kind(root: &Path) -> ProjectKind` con `pub enum ProjectKind { Sketch, Node, Other }`: `Sketch` si `check_sketch_layout` da Ok; `Node` si existe `package.json`.

- [ ] **Step 1: Tests que fallan**

```rust
#[test] fn hides_heavy_folders() { /* tempdir con node_modules/a.js, .git/x, src/app.ts → raíz contiene solo "src" */ }
#[test] fn folders_first_case_insensitive() { /* b.ts, A.ts, zeta/, Alpha/ → ["Alpha","zeta","A.ts","b.ts"] */ }
#[test] fn stops_at_max_entries() { /* 50 archivos, max 10 → total de nodos == 10 */ }
#[test] fn detects_project_kind() { /* blink/blink.ino → Sketch; package.json → Node; vacía → Other */ }
```

- [ ] **Step 2: Verificar que fallan** · **Step 3: Implementar** · **Step 4: Verificar que pasan** (`script\test.cmd`)
- [ ] **Step 5: Commit** — `feat(app): modelo del árbol de archivos`

### Task 3: Modelo de pestañas (abrir, cambiar, guardar, cerrar con cambios)

**Files:**
- Create: `crates/zeus-app/src/model/tabs.rs`
- Test: `crates/zeus-app/tests/tabs.rs`

**Interfaces:**
- Produces:
  - `pub struct Tab { pub path: PathBuf, pub saved_text: String, pub dirty: bool }`
  - `pub struct Tabs { tabs: Vec<Tab>, active: Option<usize> }` con:
    - `open(&mut self, path: PathBuf, text: String) -> usize`: si ya está abierta (comparación de rutas sin distinguir mayúsculas en Windows), la activa y no la duplica.
    - `active(&self) -> Option<&Tab>` y `set_active(usize)`.
    - `mark_edited(&mut self, current_text: &str)`: `dirty = current_text != saved_text`.
    - `save_active(&mut self, current_text: &str, write: impl FnOnce(&Path, &str) -> io::Result<()>) -> io::Result<()>`: escribe y deja `dirty = false`.
    - `close(&mut self, ix: usize) -> CloseResult`, con `pub enum CloseResult { Closed, NeedsConfirm }`: `NeedsConfirm` si la pestaña está sucia y no se cerró.
    - `force_close(ix)`, `any_dirty() -> bool`.

- [ ] **Step 1: Tests que fallan** — `reopening_activates_existing`, `edit_marks_dirty_and_back_clean` (editar y volver al texto original deja `dirty=false`), `close_dirty_needs_confirm`, `save_clears_dirty` (con un `write` falso que registra la llamada), `any_dirty_blocks_window_close`.
- [ ] **Step 2–4** (fallan → implementar → pasan)
- [ ] **Step 5: Commit** — `feat(app): modelo de pestañas con guardado y aviso de cambios`

### Task 4: Diagnósticos de compilación hacia el editor

**Files:**
- Create: `crates/zeus-app/src/model/diagnostics.rs`
- Test: `crates/zeus-app/tests/diagnostics.rs`

**Interfaces:**
- Consumes: `zeus_core::{Diagnostic, Severity}`.
- Produces:
  - `pub struct EditorMark { pub line0: u32, pub col0: u32, pub end_col0: u32, pub severity: Severity, pub message: String }`. Es 0-based; `end_col0 = col0 + 1` (gcc no da el rango).
  - `pub fn marks_for(path: &Path, sketch_dir: &Path, diags: &[Diagnostic]) -> Vec<EditorMark>`: rutas relativas a `sketch_dir`; comparación sin distinguir mayúsculas; las rutas del build (`.zeuscode\build\sketch\X.ino.cpp`) se mapean a `X.ino`.
  - `pub fn first_error(diags: &[Diagnostic]) -> Option<&Diagnostic>`: el primer `Severity::Error`.
- La UI convierte `EditorMark` en `highlighter::Diagnostic::new(Position::new(line0, col0)..Position::new(line0, end_col0), message).with_severity(...)` vía `state.diagnostics_mut()` (`clear()` + `extend`), igual que el ejemplo `editor` de gpui-component.

- [ ] **Step 1: Tests que fallan**

```rust
#[test] fn one_based_to_zero_based() { /* Diagnostic línea 13 col 5 → line0 12, col0 4, end_col0 5 */ }
#[test] fn relative_and_case_insensitive_paths_match() { /* diag "Blink.INO" con sketch_dir → coincide con <dir>/blink.ino */ }
#[test] fn build_copy_maps_to_ino() { /* "<dir>\\.zeuscode\\build\\sketch\\blink.ino.cpp" → marca en blink.ino */ }
#[test] fn other_files_are_excluded() { /* diag en util.h no aparece en marks_for(blink.ino) */ }
#[test] fn first_error_skips_warnings() { /* [warning, error] → el error */ }
```

- [ ] **Step 2–4** · **Step 5: Commit** — `feat(app): errores de compilación marcados en el código`

### Task 5: Acción ▶ (estado y orden de pasos)

**Files:**
- Create: `crates/zeus-app/src/model/run.rs`
- Test: `crates/zeus-app/tests/run.rs`

**Interfaces:**
- Consumes: `compile_and_upload`, `UploadOutcome`, `BoardError`, `PortChoice`, `DetectedPort` (Plan 1); `ProjectKind` (Task 2).
- Produces:
  - `pub enum RunState { Idle, Compiling, Uploading, Done(String), Failed(String) }`. Los textos ya traducidos con `message(lang)`.
  - `pub enum RunPlan { Upload { port: DetectedPort }, PickBoard(Vec<DetectedPort>), NoBoard, RunNode { script: Option<String>, file: Option<PathBuf> }, Nothing }`
  - `pub fn plan_run(kind: ProjectKind, choice: PortChoice, active_file: Option<&Path>, package_json: Option<&str>) -> RunPlan`. Sketch: según la placa. Node: el script `dev` si existe en `package.json`; si no, el archivo activo `.js`/`.ts` (con `node` o `npx tsx`).
  - `pub struct RunGuard { busy: bool }`: `try_start(&mut self) -> bool` (false si ya hay una corrida) y `finish(&mut self)`.
  - `pub fn outcome_text(r: &Result<UploadOutcome, BoardError>, lang: Lang) -> RunState` (`upload.ok`, `upload.ok_old_bootloader` o `message`).
- Claves i18n nuevas: `run.compiling` ("Compilando…"), `run.uploading` ("Subiendo a la placa…"), `upload.ok` ("¡Listo! El programa ya corre en la placa"), `upload.ok_old_bootloader` ("¡Listo! (tu placa usa el bootloader viejo: lo recordé para este proyecto)"), `run.pick_board` ("Elegí la placa"), con su versión en inglés.

- [ ] **Step 1: Tests que fallan** — `sketch_with_one_board_uploads`, `sketch_with_two_boards_asks`, `sketch_without_board_says_connect`, `node_prefers_dev_script`, `node_without_script_runs_active_ts_with_tsx`, `guard_blocks_second_run`, `old_bootloader_text`.
- [ ] **Step 2–4** · **Step 5: Commit** — `feat(app): plan de la acción Compilar y subir`

### Task 6: Monitor serie (buffer y coordinación con la subida)

**Files:**
- Create: `crates/zeus-app/src/model/serial.rs`
- Test: `crates/zeus-app/tests/serial.rs`

**Interfaces:**
- Consumes: `monitor_command(port, baud, data_dir)` (Plan 1).
- Produces:
  - `pub struct SerialBuffer { lines: VecDeque<String>, partial: String, max_lines: usize }`; `new(max_lines)` (por defecto `2000`); `push_bytes(&mut self, bytes: &[u8])`: decodifica UTF-8 con pérdida, separa por `\n`, quita `\r`, guarda la línea incompleta en `partial`, descarta las líneas más viejas; `lines() -> impl Iterator<Item=&str>`; `clear()`.
  - `pub const BAUD_RATES: [u32; 6] = [9600, 19200, 38400, 57600, 115200, 250000];` (por defecto `9600`).
  - `pub struct MonitorCoordinator { open_port: Option<String> }`: `before_upload(&mut self, port: &str) -> bool` (true = había que cerrarlo y queda marcado para reabrir); `after_upload(&mut self) -> Option<String>` (el puerto a reabrir).

- [ ] **Step 1: Tests que fallan** — `splits_lines_and_strips_cr` (`"a\r\nb\r\nc"` → líneas `a`,`b`; partial `c`), `joins_partial_across_pushes`, `drops_oldest_beyond_max`, `invalid_utf8_does_not_panic`, `monitor_closed_for_upload_and_reopened`.
- [ ] **Step 2–4** · **Step 5: Commit** — `feat(app): monitor serie y coordinación con la subida`

### Task 7: La ventana de trabajo (GPUI)

**Files:**
- Create: `crates/zeus-app/src/ui/mod.rs`, `src/ui/workspace.rs` (vista raíz), `src/ui/file_tree.rs`, `src/ui/tabs_bar.rs`, `src/ui/status.rs`, `src/ui/serial_panel.rs`
- Modify: `crates/zeus-app/src/main.rs` (solo arranca la app y abre `Workspace`)
- Test: manual (lista abajo) + los tests de modelo existentes en verde.

**Interfaces:**
- Consumes: todo `model::*` (Tasks 2 a 6); `EditorState::{set_highlighter, set_value, text, diagnostics_mut}`, `tree`/`TreeState::set_items`, `StatusBar`, `cx.prompt_for_paths`.
- Produces: la vista `Workspace`, organizada así:
  - **Izquierda:** el árbol de archivos (Task 2), redimensionable, de 240 px.
  - **Centro:** la barra de pestañas (Task 3) y el `Editor`.
  - **Abajo:** el panel del monitor serie, que se puede plegar (Task 6).
  - **Barra de estado:** `[▶ Compilar y subir]`, el selector de placa y puerto (con `PortChoice::Many` muestra un `select`), el selector de baudios y el texto de `RunState`.
  - **Atajos:** `Ctrl+O` abrir carpeta, `Ctrl+S` guardar, `Ctrl+R` ▶, `Ctrl+W` cerrar pestaña. Si la pestaña está sucia, aparece un diálogo de confirmación con "Guardar", "No guardar" y "Cancelar".
  - **Después de compilar:** se pintan las marcas (Task 4) en la pestaña activa. Click en el texto de error → se abre el archivo de `first_error` en su línea.
  - **Al cerrar la ventana:** si `any_dirty()`, aparece el mismo diálogo.

- [ ] **Step 1: Implementar** las vistas conectando los modelos. Cada vista en su archivo; ninguna lógica de decisión fuera de `model/`.
- [ ] **Step 2: Build** — `script\build.cmd build --release -p zeus-app` → OK, sin warnings (`clippy -D warnings`).
- [ ] **Step 3: Prueba manual** con `examples\blink` (anotar cada resultado en el commit):
  1. Abrir la carpeta: el árbol muestra `blink.ino` y oculta `.zeuscode`.
  2. Editar: la pestaña muestra `●`. `Ctrl+W`: aparece el diálogo. `Ctrl+S`: se guarda y desaparece el `●`.
  3. Borrar un `;` y tocar ▶: aparece "Compilando…", después el error queda marcado en la línea y el texto de error en la barra.
  4. Corregir y tocar ▶ **sin placa**: "Conectá la placa por USB".
  5. **Con el Nano enchufado:** la subida termina en "¡Listo!", o con el texto del bootloader viejo. Anotar cuál.
  6. Abrir el monitor a 9600 con un sketch que haga `Serial.println`: se ven las líneas. Tocar ▶ con el monitor abierto: se cierra, sube y se reabre solo.
  7. RAM con el sketch abierto, medida con `Get-Process zeuscode`: menos de 300 MB.
- [ ] **Step 4: Commit** — `feat(app): ventana de trabajo con árbol, pestañas, ▶ y monitor serie`

### Task 8: Tema seleccionable (pedido de Juan durante la ejecución)

**Files:**
- Create: `crates/zeus-app/src/model/settings.rs`, `src/ui/theme_picker.rs`
- Test: `crates/zeus-app/tests/settings.rs`

**Interfaces:**
- Produces:
  - `pub enum Appearance { System, Light, Dark }`
  - `#[derive(Serialize, Deserialize, Default)] pub struct Settings { pub appearance: Appearance, pub theme: Option<String>, pub lang: Option<String> }`; `Settings::load(dir: &Path) -> Settings` (`settings.toml`; si no existe o está roto → `Default`, nunca panic) y `save(&self, dir) -> io::Result<()>`.
  - `pub fn settings_dir() -> PathBuf` = `%APPDATA%\ZeusCode`.
- UI: selector en la barra de estado y en la paleta (`Ctrl+K T`): Claro / Oscuro / Sistema + los temas de `ThemeRegistry`; vista previa al pasar el mouse (`Theme::change` + tema); guarda al elegir; al arrancar aplica lo guardado (`Theme::sync_system_appearance` si es `System`).

- [ ] **Step 1: Tests que fallan** — `defaults_to_system`, `roundtrip_save_load` (tema "Tokyo Night", Dark), `broken_file_falls_back_to_default`.
- [ ] **Step 2–4** · **Step 5: Prueba manual:** elegir Catppuccin oscuro, cerrar y abrir → sigue igual. · **Commit** — `feat(app): tema seleccionable y guardado`

---

## Hecho (Plan 2A)

- `script\test.cmd` en verde y `clippy -D warnings` limpio.
- La prueba manual de la Task 7 pasa. El paso 5 depende de tener el Nano enchufado; si no estuvo, queda anotado como pendiente.
