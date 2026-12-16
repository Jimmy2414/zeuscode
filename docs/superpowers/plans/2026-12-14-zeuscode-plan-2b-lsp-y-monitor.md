# ZeusCode — Plan 2B: errores mientras escribís (LSP) y monitor de consumo

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** que el editor muestre errores **mientras escribís**, autocompletado y hover para Arduino (`.ino`), JS y TS; y agregar el monitor de consumo `⚡ CPU % · RAM MB` con su panel de procesos y botón **Detener**.

**Architecture:**
- **Cliente LSP propio** en `zeus-lsp`: JSON-RPC sobre stdio con hilos lectores, sin runtime async. La UI lo envuelve en los traits `CompletionProvider` y `HoverProvider` de gpui-component, y pasa `publishDiagnostics` a `diagnostics_mut()`.
- **Arduino:** `.ino` va por **`arduino-language-server`** (Arduino, AGPL-3.0, proceso aparte), que maneja la traducción `.ino` ↔ `.ino.cpp` y lanza clangd. Es lo mismo que usa el Arduino IDE 2.
- **JS y TS:** `typescript-language-server --stdio`.
- **Monitor de consumo:** usa `sysinfo` sobre el árbol de procesos de ZeusCode.

**Tech Stack:** Rust, `lsp-types` 0.97 (feature `proposed`, la misma versión que gpui-component), `serde_json`, `sysinfo` y `gpui-kit` (rev `8a76aa0…`).

**Spec:** `docs/superpowers/specs/2026-12-14-zeuscode-design.md`, sección 6.3 ("Errores y sugerencias en la línea, autocompletado y hover…" y "Monitor de consumo") y sección 5.1.

## Global Constraints

- Build y tests **solo** con `script\build.cmd` y `script\test.cmd` (H-66).
- Los procesos hijos no abren consolas (`no_console_window`), se detienen con `taskkill /T` (H-72) y se cierran al salir de ZeusCode.
- El proceso de ZeusCode usa menos de 300 MB de RAM. Los servidores LSP se cuentan aparte en el monitor y se apagan después de `DEFAULT_IDLE` (600 s) sin uso, como ya hace `LspManager`.
- Todo texto visible pasa por `t`/`tf`.
- Las posiciones LSP son **UTF-16**; las del editor (`Position`) son **caracteres**; las del modelo (`Rope`) son **bytes**. Siempre se convierte con las funciones de la Task 3.
- Las rutas que van a un servidor pasan por `real_path` (H-71) y se mandan como URI `file:///C:/...`.
- Si un servidor no está instalado o se cae, el editor sigue funcionando igual, sin errores en vivo, y la barra lo dice una sola vez.

## Review Focus

1. **Un servidor que se cuelga o se cierra** (se mata clangd): no se cuelga la UI, las peticiones pendientes terminan con error y la barra avisa "Los errores en vivo se apagaron". → test en Task 2.
2. **Textos con ñ, tildes y emojis**: los subrayados y los autocompletados caen en la columna correcta. → test en Task 3.
3. **Escribir rápido en un archivo grande**: no se manda el archivo entero en cada tecla. `didChange` se agrupa cada 300 ms. → test en Task 3.
4. **Respuestas que llegan desordenadas o partidas en varios bloques** del pipe. → test en Task 1.
5. **Un proceso al 80 % de CPU por 30 s**: aparece el aviso una sola vez y desaparece cuando baja. → test en Task 5.

---

### Task 1: Mensajes JSON-RPC (Content-Length)

**Files:**
- Create: `crates/zeus-lsp/src/jsonrpc.rs`
- Test: `crates/zeus-lsp/tests/jsonrpc.rs`

**Interfaces:**
- Produces:
  - `pub fn encode(msg: &serde_json::Value) -> Vec<u8>`: arma `Content-Length: N\r\n\r\n{json}`, con N en bytes.
  - `pub struct Decoder`: `push(&mut self, bytes: &[u8]) -> Vec<Result<Value, String>>`. Guarda el resto incompleto, ignora otros encabezados (`Content-Type`) y devuelve `Err` ante JSON inválido o un encabezado sin longitud, sin perder los mensajes siguientes.
  - `pub enum Incoming { Response { id: i64, result: Result<Value, String> }, Notification { method: String, params: Value }, Request { id: Value, method: String, params: Value } }` y `pub fn classify(v: Value) -> Option<Incoming>`.

- [ ] **Step 1: Tests que fallan:**
  - `encode_counts_bytes_not_chars`: un mensaje con "ñ" declara la longitud en bytes.
  - `decodes_message_split_in_three_pushes`.
  - `decodes_two_messages_in_one_push`.
  - `ignores_content_type_header`.
  - `bad_json_is_error_and_next_message_still_decodes`.
  - `classifies_response_error_notification_and_server_request`.
- [ ] **Step 2–4**: los tests fallan, implementar, los tests pasan.
- [ ] **Step 5: Commit**: `feat(lsp): mensajes JSON-RPC con Content-Length`

### Task 2: Cliente LSP (peticiones, notificaciones y caídas)

**Files:**
- Create: `crates/zeus-lsp/src/client.rs`
- Test: `crates/zeus-lsp/tests/client.rs`, con un servidor falso sobre `std::io::pipe()` en un hilo.

**Interfaces:**
- Consumes: Task 1.
- Produces:
  - `pub struct LspClient`.
    - `LspClient::start(reader: impl Read + Send + 'static, writer: impl Write + Send + 'static, on_notify: impl Fn(String, Value) + Send + 'static) -> LspClient`. Lanza un hilo lector. Las peticiones del servidor (como `workspace/configuration` y `window/workDoneProgress/create`) se responden solas con `null`.
    - `request(&self, method: &str, params: Value) -> std::sync::mpsc::Receiver<Result<Value, String>>`.
    - `request_blocking(&self, method, params, timeout: Duration) -> Result<Value, String>`.
    - `notify(&self, method: &str, params: Value) -> Result<(), String>`.
    - `is_alive(&self) -> bool`.
  - Si el pipe se cierra (EOF o error), todas las peticiones pendientes reciben `Err("server closed")`, las nuevas fallan enseguida y se llama `on_notify("$/zeus/closed", Value::Null)`.
- [ ] **Step 1: Tests que fallan:**
  - `request_gets_its_own_response_even_out_of_order`: el servidor falso responde 2 y después 1.
  - `notifications_reach_callback`.
  - `server_requests_are_answered_with_null`.
  - `pending_requests_fail_when_server_dies`.
  - `requests_after_death_fail_immediately`.
  - `request_blocking_times_out`.
- [ ] **Step 2–4** · **Step 5: Commit**: `feat(lsp): cliente LSP sobre stdio`

### Task 3: Documento LSP (posiciones UTF-16, URIs y cambios agrupados)

**Files:**
- Create: `crates/zeus-lsp/src/document.rs`
- Test: `crates/zeus-lsp/tests/document.rs`

**Interfaces:**
- Produces:
  - `pub fn path_to_uri(path: &Path) -> String`: `C:\Mis Cosas\a ñ.ino` → `file:///C:/Mis%20Cosas/a%20%C3%B1.ino`.
  - `pub fn uri_to_path(uri: &str) -> Option<PathBuf>`: la conversión inversa, que acepta `file:///c%3A/...` como lo manda clangd.
  - `pub fn char_col_to_utf16(line: &str, char_col: u32) -> u32` y `pub fn utf16_to_char_col(line: &str, utf16: u32) -> u32`. Con un emoji la diferencia es 2 a 1. Si la columna se pasa del final de la línea, se recorta.
  - `pub fn lsp_language_id(path: &Path) -> Option<&'static str>`: `cpp` para `.ino`, `.cpp`, `.h` y `.c`; `javascript`, `typescript`, `javascriptreact` y `typescriptreact` para JS y TS.
  - `pub struct ChangeBatcher { delay: Duration }`:
    - `edited(&mut self, now: Instant)`;
    - `due(&mut self, now: Instant) -> bool`: es true una sola vez, cuando pasaron `delay` (300 ms) desde la última edición;
    - `flush_now(&mut self) -> bool`: para guardar o compilar.
  - `pub struct OpenDocs`:
    - `open(&mut self, uri) -> Option<i32>`: devuelve la versión 1 la primera vez y `None` si el documento ya estaba abierto;
    - `next_version(&mut self, uri) -> i32`;
    - `close(&mut self, uri) -> bool`.
- [ ] **Step 1: Tests que fallan:**
  - `uri_roundtrip_with_spaces_and_enie`.
  - `parses_clangd_style_encoded_drive`.
  - `utf16_with_emoji_and_enie`: en `"ñ😀x"`, la columna de caracteres 2 es la 3 en UTF-16.
  - `clamps_past_end_of_line`.
  - `language_ids`.
  - `batcher_waits_300ms_after_last_keystroke`: 10 ediciones seguidas generan un solo `due`.
  - `flush_now_only_when_pending`.
  - `versions_increase_per_document`.
- [ ] **Step 2–4** · **Step 5: Commit**: `feat(lsp): posiciones UTF-16, URIs y cambios agrupados`

### Task 4: Qué servidor lanzar (Arduino y TS)

**Files:**
- Modify: `crates/zeus-lsp/src/lib.rs` (`spec_for`), `crates/zeus-lsp/tests/` (tests existentes de `spec_for`)
- Create: `crates/zeus-lsp/src/servers.rs`

**Interfaces:**
- Produces:
  - `pub struct ToolPaths { pub arduino_cli: PathBuf, pub arduino_cli_config: PathBuf, pub arduino_language_server: Option<PathBuf>, pub clangd: Option<PathBuf>, pub ts_server: Option<PathBuf> }`.
  - `pub fn find_tools(tool_dirs: &[PathBuf], data_dir: &Path) -> ToolPaths`. Busca `arduino-language-server.exe` y `clangd.exe` en `tool_dirs`, en este orden: `%LOCALAPPDATA%\ZeusCode\tools` y la carpeta de recursos del Arduino IDE. Busca `typescript-language-server.cmd` en `tools\ts\node_modules\.bin` y después en el PATH.
  - `spec_for(lang, project_root, fqbn: Option<&str>, tools: &ToolPaths) -> Option<ServerSpec>`:
    - **Arduino:** `arduino-language-server -cli <cli> -cli-config <cfg> -clangd <clangd> -fqbn <fqbn o arduino:avr:uno> -no-real-time-diagnostics=false`, con `cwd` en el sketch.
    - **TS/JS:** `<ts_server> --stdio`.
    - `None` si falta el binario.
  - Clave nueva `lsp.missing` ("Errores en vivo no disponibles: falta {tool}. Se instala con ZeusCode.") y `lsp.closed` ("Los errores en vivo se apagaron (el servidor se cerró). Reabrí el archivo para reintentar.").
- [ ] **Step 1: Tests que fallan:**
  - `arduino_uses_language_server_with_cli_config_and_fqbn`.
  - `arduino_without_language_server_is_none`.
  - `ts_prefers_bundled_server_over_path`.
  - `finds_tools_in_first_dir_that_has_them`.
  - Actualizar los tests viejos de `spec_for`.
- [ ] **Step 2–4** · **Step 5: Commit**: `feat(lsp): arduino-language-server para .ino y TS server`

### Task 5: Monitor de consumo (modelo)

**Files:**
- Create: `crates/zeus-app/src/model/usage.rs`
- Modify: `crates/zeus-app/Cargo.toml` (`sysinfo`)
- Test: `crates/zeus-app/tests/usage.rs`

**Interfaces:**
- Produces:
  - `pub struct ProcSample { pub pid: u32, pub parent: Option<u32>, pub name: String, pub cpu: f32, pub ram_bytes: u64 }`.
  - `pub struct UsageRow { pub pid: u32, pub label: String, pub cpu: f32, pub ram_mb: u64 }`.
  - `pub fn rows(root_pid: u32, samples: &[ProcSample], labels: &HashMap<u32, String>) -> (UsageRow /*total*/, Vec<UsageRow>)`:
    - una fila por cada **hijo directo** de ZeusCode, sumando todos sus descendientes;
    - la fila de ZeusCode solo ("Editor") va primero;
    - el total suma todo;
    - los procesos ajenos al árbol no aparecen.
  - `pub struct CpuAlarm { threshold: f32, window: Duration }`, que por defecto es 80 % y 30 s. `update(&mut self, pid, cpu, now) -> Option<AlarmEvent>`, con `pub enum AlarmEvent { Started(u32), Cleared(u32) }`. Avisa una sola vez por cada episodio.
  - `pub fn sample_system(sys: &mut sysinfo::System) -> Vec<ProcSample>`: lo único que usa `sysinfo`, sin test unitario.
- Claves i18n: `usage.editor` ("Editor"), `usage.serial` ("Monitor serie"), `usage.lsp` ("Errores en vivo ({lang})"), `usage.process` ("Programa"), `usage.stop` ("Detener"), `usage.high_cpu` ("{name} usa mucho CPU hace más de 30 s").
- [ ] **Step 1: Tests que fallan:**
  - `sums_grandchildren_into_direct_child`.
  - `foreign_processes_are_excluded`.
  - `editor_row_first_and_total_sums_all`.
  - `alarm_fires_once_after_30s_over_80`.
  - `alarm_clears_when_cpu_drops`.
  - `short_spike_does_not_alarm`.
- [ ] **Step 2–4** · **Step 5: Commit**: `feat(app): modelo del monitor de consumo`

### Task 6: LSP en el editor (UI)

**Files:**
- Create: `crates/zeus-app/src/ui/lsp_bridge.rs`
- Modify: `crates/zeus-app/src/ui/workspace.rs`
- Test: manual (abajo) y los tests de modelo existentes en verde.

**Interfaces:**
- Consumes: Tasks 2, 3 y 4, y `LspManager` (Plan 1) para el apagado por inactividad.
- Produces:
  - `struct LspBridge`: un `LspClient` por cada par (lenguaje, carpeta del proyecto). Al arrancar hace `initialize` con `rootUri`, `capabilities.textDocument.{publishDiagnostics, completion, hover}` y `general.positionEncodings: ["utf-16"]`, y después manda `initialized`.
  - Implementa `CompletionProvider` y `HoverProvider` (gpui-component). Convierte el offset en bytes del `Rope` a una posición LSP (UTF-16) y convierte de vuelta los rangos de `textEdit` de cada item a columnas de caracteres.
  - `publishDiagnostics` → marcas en la pestaña de ese URI. Si la pestaña tiene diagnósticos de compilación recientes, se muestran **los dos** (los de compilación ganan si caen en la misma línea).
  - `didOpen` al abrir una pestaña; `didChange` con texto completo a través del `ChangeBatcher`; `didSave` al guardar; `didClose` al cerrar.
  - Al cambiar la placa (FQBN), se reinicia el servidor de Arduino de ese sketch.
  - Al salir, `shutdown` + `exit` con 1 s de espera y después `taskkill /T` (H-72).

- [ ] **Step 1: Implementar** con la lógica de decisión en `zeus-lsp` o `model/`.
- [ ] **Step 2: Build y clippy** (`-D warnings`).
- [ ] **Step 3: Prueba manual**, con `typescript-language-server` instalado para pruebas en `%LOCALAPPDATA%\ZeusCode\tools\ts` (`npm install --prefix … typescript-language-server typescript`). Anotar el resultado en el commit.
  1. En `blink.ino`, escribir `digitalWrit(13, HIGH);`. En pocos segundos aparece el subrayado sin tocar ▶.
  2. Escribir `digitalW` → el autocompletado ofrece `digitalWrite`.
  3. Hover sobre `pinMode` → muestra la firma.
  4. En `index.ts`, `const n: number = "hola";` → error en vivo. En `.js`, autocompletar `console.lo`.
  5. Línea con `ñ` y un emoji antes del error → el subrayado cae en la columna correcta.
  6. Matar clangd desde el Administrador de tareas → aparece el aviso `lsp.closed` y el editor sigue funcionando.
- [ ] **Step 4: Commit**: `feat(app): errores en vivo, autocompletado y hover`

### Task 7: Monitor de consumo (UI)

**Files:**
- Create: `crates/zeus-app/src/ui/usage_panel.rs`
- Modify: `crates/zeus-app/src/ui/workspace.rs` (barra de estado)

**Interfaces:**
- Consumes: Task 5 y los PIDs y etiquetas de los procesos que lanza ZeusCode (salida, monitor serie y servidores LSP).
- Produces:
  - `⚡ {cpu}% · {ram} MB` en la barra de estado, muestreado cada 2 s en segundo plano.
  - Al hacer click, un popover con la tabla de procesos (nombre, CPU, RAM y botón **Detener** con `taskkill /T`). El editor no tiene botón Detener.
  - La alarma (`AlarmEvent::Started`) muestra una notificación con `usage.high_cpu`.
- [ ] **Step 1: Implementar** · **Step 2: Build y clippy** · **Step 3: Prueba manual**:
  1. La barra muestra CPU y RAM.
  2. Correr `zeus-long.js` → aparece la fila "Programa" y Detener la termina (no queda `node`).
  3. Con LSP activo aparece la fila "Errores en vivo (Arduino)".
  4. Un script con un bucle infinito (`while(true){}`) → aparece el aviso a los 30 s.
- [ ] **Step 4: Commit**: `feat(app): monitor de consumo con Detener`

---

## Hecho (Plan 2B)

- `script\test.cmd` en verde y `clippy -D warnings` limpio.
- Pasan las pruebas manuales de las Tasks 6 y 7. Si alguna no se pudo hacer (por ejemplo, la Pico), queda anotada.
- **Riesgo de licencia anotado:** `arduino-language-server` es AGPL-3.0. Se usa como proceso aparte, lo que es compatible con GPL-3.0, pero el instalador del Plan 3 tiene que incluir el link a su código fuente.
