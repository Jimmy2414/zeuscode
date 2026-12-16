# ZeusCode — Plan 2D: terminal expandible, guía "Conectar con GitHub" e importar config

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** que la terminal se pueda agrandar, que el panel de Git enseñe paso a paso (con el comando real) cómo iniciar, identificarse, loguearse, vincular un repo y hacer el primer push, y que se pueda traer tema y tamaño de letra de VS Code, Cursor, Antigravity o Zed.

**Architecture:**
- **Lógica pura y testeable fuera de la UI:**
  - `zeus-git/src/connect.rs`: detecta qué pasos faltan y arma los comandos;
  - `zeus-app/src/model/import.rs`: encuentra los editores instalados, lee su JSONC y mapea el tema.
- **UI:**
  - `workspace.rs` pasa el panel de abajo a un `v_resizable`;
  - `git_panel.rs` dibuja la tarjeta de pasos y emite `GitPanelEvent::RunInTerminal(String)`. El workspace abre la terminal y escribe la línea.

**Tech Stack:** Rust, `gpui-kit` (rev `8a76aa0…`, `v_resizable` + `on_resize` + `size_range`), `json5` (JSONC tolerante), `git` y `gh` por `CommandRunner`.

**Spec:** `docs/superpowers/specs/2026-12-14-zeuscode-terminal-login-importar-design.md` (secciones A, B y C).

## Global Constraints

- Build y tests **solo** con `script\build.cmd` y `script\test.cmd` (H-66). Clippy sin warnings.
- **Nada bloquea el hilo de la UI:** `connect_steps` y `gh auth status` corren en segundo plano, como los demás comandos de git del 2C.
- ZeusCode **nunca lee, guarda ni loguea tokens**. El login lo hacen `gh` o el Git Credential Manager, siempre en la terminal visible.
- Los comandos que la guía manda a la terminal se arman con `sh_quote` (nunca interpolando texto del usuario sin comillas).
- Todo texto visible pasa por `t`/`tf` (`zeus-core/locales/{es,en}.toml`).
- Los repos nuevos se crean **privados** por defecto (`--private`); `--public` solo si se tilda la casilla.
- Panel de abajo: mínimo **120 px**; máximo = alto del centro − **120 px**; por defecto **240 px**.
- Importar config solo lee los archivos de otros editores; **nunca los modifica**.

## Review Focus

1. **Repo sin `origin`** (el caso real de Juan, 2026-12-14): push y pull muestran "falta vincular el repo" y abren la guía en el paso Remoto, **nunca** "No hay conexión". El stderr `fatal: 'origin' does not appear to be a git repository` / `Could not read from remote repository` tiene que dar `NoUpstream`. → test `origin_missing_is_no_upstream` en Task 2.
2. **Nombre o email con comillas, espacios o ñ** (`Juan Ignacio Muñoz`, `O'Brien`): el comando que va a la terminal queda bien citado. → test `quote_handles_single_quote_and_n` en Task 2.
3. **`gh` no instalado:** el paso Login no ofrece `gh auth login`, sino que explica la ventana de Git y da el link de instalación. → test `login_without_gh` en Task 2.
4. **settings.json de VS Code o Cursor con comentarios, comas al final o archivo roto:** se importa lo que se pueda; con un archivo roto, el editor no aparece en la lista (sin crash). → tests `jsonc_with_comments_and_trailing_commas` y `broken_json_is_skipped` en Task 1.
5. **Achicar la ventana con la terminal grande o maximizada:** el editor nunca queda en 0 px y la altura guardada se recorta al rango válido al volver a abrir. → test `clamp_bottom_height` en Task 1.

---

### Task 1: Settings nuevos + importar config (lógica pura)

**Files:**
- Modify: `crates/zeus-app/src/model/settings.rs`, `crates/zeus-app/src/model/mod.rs`, `crates/zeus-app/Cargo.toml` (`json5 = "0.4"`)
- Create: `crates/zeus-app/src/model/import.rs`
- Test: `crates/zeus-app/tests/settings.rs` (actualizar `roundtrip_save_load` a `..Default::default()`), `crates/zeus-app/tests/import.rs`

**Interfaces — Produces:**
- `Settings` suma `#[serde(default)] pub bottom_height: Option<f32>` y `#[serde(default)] pub font_size: Option<f32>`.
- `pub fn clamp_bottom_height(h: f32, center_height: f32) -> f32`: el rango es `[120, center_height − 120]`; si `center_height < 240`, devuelve 120.
- `pub enum EditorKind { VsCode, Cursor, Antigravity, Zed }`, con `label(&self) -> &'static str` ("VS Code", "Cursor", "Antigravity", "Zed").
- `pub struct ImportSource { pub kind: EditorKind, pub path: PathBuf }`.
- `pub fn find_sources(appdata: &Path, home: &Path) -> Vec<ImportSource>`. Rutas:
  - `appdata\Code\User\settings.json`, `appdata\Cursor\User\settings.json`, `appdata\Antigravity\User\settings.json`;
  - Zed: `appdata\Zed\settings.json`, y si no existe, `home\.config\zed\settings.json`.
  - Solo entran los que existen y además parsean.
- `pub struct ImportedPrefs { pub appearance: Option<Appearance>, pub theme_hint: Option<String>, pub font_size: Option<f32> }`.
- `pub fn read_prefs(kind: EditorKind, text: &str) -> Option<ImportedPrefs>` (`None` si el JSON5 no parsea):
  - VS Code, Cursor y Antigravity: `workbench.colorTheme` y `editor.fontSize`;
  - Zed: `theme` como texto, o el objeto `{mode, light, dark}`, donde el modo elige cuál usar y `"system"` → `Appearance::System`; y `buffer_font_size`.
  - La apariencia sale del nombre: si contiene "light" → Light, si no, Dark.
- `pub fn match_theme(hint: &str, available: &[String]) -> Option<String>`:
  - normaliza ambos lados (minúsculas, sin espacios, `-` ni `_`);
  - primero busca igualdad exacta; si no hay, el disponible cuyo nombre normalizado está contenido en el hint o lo contiene, prefiriendo el más largo.

- [ ] **Step 1: Tests que fallan** (`tests/import.rs`, con `TempDir` y textos reales):
  - `jsonc_with_comments_and_trailing_commas`: el texto `"{ // x\n \"workbench.colorTheme\": \"Tokyo Night\", \"editor.fontSize\": 15, }"` da `theme_hint == Some("Tokyo Night")`, `font_size == Some(15.0)` y `appearance == Some(Dark)`.
  - `broken_json_is_skipped`: `read_prefs(VsCode, "{ nope")` da `None`, y `find_sources` no lista ese archivo.
  - `zed_theme_object_uses_mode`: `{"theme":{"mode":"light","light":"Ayu Light","dark":"One Dark"},"buffer_font_size":15}` da `Light`, `"Ayu Light"` y `15.0`.
  - `zed_system_mode`: `mode: "system"` da `Appearance::System`.
  - `match_theme_normalizes`: con available `["Tokyo Night","Ayu Light","Ayu Dark","Gruvbox Dark"]`: `"tokyo-night"` → `"Tokyo Night"`, `"Ayu Dark"` → `"Ayu Dark"`, `"Default Dark Modern"` → `None`.
  - `find_sources_only_existing`: con Cursor y Zed creados en un `TempDir`, devuelve exactamente `[Cursor, Zed]`.
  - `clamp_bottom_height`: `(50, 800)` → 120; `(900, 800)` → 680; `(300, 800)` → 300; `(300, 200)` → 120.
  - En `settings.rs`: `old_file_without_new_fields_loads` (un TOML con solo `appearance = "dark"` carga con `bottom_height == None` y `font_size == None`).
- [ ] **Step 2: RED** con `script\test.cmd`: fallan porque no existe `model::import`.
- [ ] **Step 3: Implementar** `import.rs` y los campos nuevos.
- [ ] **Step 4: GREEN** con `script\test.cmd` + clippy.
- [ ] **Step 5: Commit**: `feat(app): leer tema y letra de VS Code, Cursor, Antigravity y Zed`.

### Task 2: `zeus-git` — pasos de "Conectar con GitHub" y comandos

**Files:**
- Create: `crates/zeus-git/src/connect.rs` (y `pub mod` + re-export en `lib.rs`)
- Modify: `crates/zeus-git/src/explain.rs`, `crates/zeus-core/locales/{es,en}.toml` (`git.problem.no_upstream`)
- Test: `crates/zeus-git/tests/connect.rs`, `crates/zeus-git/tests/parse.rs`

**Interfaces:**
- Consumes: `CommandRunner`, `is_repo`, `GitProblem` (2C).
- Produces:
  - `pub enum ConnectStep { Init, Identity { name: String, email: String }, Login { gh_installed: bool }, Remote { suggested_name: String }, FirstPush { branch: String } }`. `Identity` trae lo que ya haya configurado, que puede estar vacío.
  - `pub enum ConnectState { Steps(Vec<ConnectStep>), Connected { url: String } }`.
  - `pub fn connect_state(runner: &dyn CommandRunner, dir: &Path) -> ConnectState`. Arma los pasos en orden y solo con los que faltan:
    - Init si `!is_repo`; en ese caso los pasos Remote y FirstPush se agregan igual.
    - Identity si `git config user.name` o `user.email` están vacíos.
    - Login si `gh` no existe o `gh auth status` sale con código ≠ 0.
    - Remote si `git remote get-url origin` falla, con `suggested_name` = nombre de la carpeta.
    - FirstPush si la rama actual no tiene upstream.
    - Si no falta ninguno: `Connected { url }`.
  - `pub fn sh_quote(s: &str) -> String`: comillas simples de bash; cada `'` se reemplaza por `'\''`.
  - `pub enum RemoteChoice { Create { public: bool }, Existing { url: String } }`.
  - Comandos que arma cada paso:
    - `pub fn init_command() -> String`: `git init && git add -A && git commit -m 'Primer commit'`.
    - `pub fn identity_command(name: &str, email: &str) -> String`: `git config --global user.name <q> && git config --global user.email <q>`.
    - `pub fn login_command() -> &'static str`: `gh auth login --web --git-protocol https`.
    - `pub fn remote_command(choice: &RemoteChoice, name: &str) -> String`:
      - `Create`: `gh repo create <q name> --private|--public --source=. --push`;
      - `Existing`: `git remote add origin <q url> && git push -u origin HEAD`.
    - `pub fn first_push_command(branch: &str) -> String`: `git push -u origin <q branch>`.
- **Cambio en `explain`:** `"does not appear to be a git repository"` y `"no such remote"` → `NoUpstream`, chequeado **antes** que Offline.
- **Texto nuevo de `git.problem.no_upstream`:**
  - es: "Este proyecto todavía no está vinculado a un repo. Abrí **Conectar con GitHub** y te muestro los comandos"
  - en: "This project isn't linked to a repo yet. Open **Connect to GitHub** and I'll show you the commands"
- [ ] **Step 1: Tests que fallan:**
  - `origin_missing_is_no_upstream` (en `parse.rs`): `explain("fatal: 'origin' does not appear to be a git repository\nfatal: Could not read from remote repository.")` da `Some(NoUpstream)`.
  - `quote_handles_single_quote_and_n`: `sh_quote("O'Brien Muñoz")` da `'O'\''Brien Muñoz'`, e `identity_command("Juan Ignacio Muñoz","a@b.c")` da exactamente `git config --global user.name 'Juan Ignacio Muñoz' && git config --global user.email 'a@b.c'`.
  - `fresh_folder_needs_everything`: con un runner falso donde `rev-parse` falla, `user.name` está vacío y `gh` no existe, los pasos son `[Init, Identity{..}, Login{gh_installed:false}, Remote{suggested_name:"mi-app"}, FirstPush{..}]`.
  - `login_without_gh`: `Login { gh_installed: false }` cuando el runner devuelve "not found" para `gh`.
  - `linked_repo_is_connected`: con todo configurado, `origin` = `https://github.com/x/y.git` y upstream presente, da `Connected { url: "https://github.com/x/y.git" }`.
  - `remote_command_private_by_default`: `remote_command(&Create{public:false}, "zeuscode")` da `gh repo create 'zeuscode' --private --source=. --push`.
  - Un test real con `git` en un `TempDir` (`real_repo_without_origin_needs_remote`): `git init` + identidad local + commit → los pasos incluyen `Remote` y `FirstPush`, y no incluyen `Init` ni `Identity`.
- [ ] **Step 2: RED.** **Step 3: Implementar.** **Step 4: GREEN** + clippy.
- [ ] **Step 5: Commit**: `feat(git): pasos para conectar con GitHub y comandos citados`.

### Task 3: UI — terminal expandible

**Files:**
- Modify: `crates/zeus-app/src/ui/workspace.rs` (`render` ~1400 y `render_output` ~1134-1204), locales

**Interfaces:**
- Consumes: `Settings.bottom_height`, `clamp_bottom_height` (Task 1).
- Produces: `Workspace { bottom_max: bool, .. }`; acción `ToggleBottomMax`.

**Comportamiento:**
- El centro pasa a `v_resizable("center")`: un panel con las pestañas y el editor (o el diff), y un panel de abajo con `size(px(bottom_height.unwrap_or(240.)))` y `size_range(px(120.)..)`. El tope superior se aplica con `clamp_bottom_height` sobre el alto del centro.
- `on_resize` guarda la altura en `settings.bottom_height`. Se guarda al **soltar**, no en cada pixel: solo si cambió más de 4 px desde la última vez que se guardó.
- Botón **⤢** en el encabezado del panel (textos `bottom.maximize` y `bottom.restore`). Cuando `bottom_max` está activo, se oculta el panel del editor (`visible(false)`) y el de abajo ocupa todo. Al volver, recupera la altura de antes.
- `on_toggle_terminal` (el atajo existente) sigue mostrando y ocultando el panel. Al ocultarlo, se apaga `bottom_max`.
- La terminal ya recalcula sus columnas y filas en cada repintado (`fit`), así que no hace falta nada más en `terminal_view.rs`. Verificarlo en la prueba manual.
- [ ] **Step 1: Implementar.** **Step 2: Build + tests + clippy.**
- [ ] **Step 3: Prueba manual:**
  1. Arrastrar el borde hacia arriba y hacia abajo: la terminal se redimensiona, `ls` y `htop` se reacomodan, y no se puede tapar el editor.
  2. ⤢ maximiza y ⤡ restaura a la altura anterior.
  3. Cerrar y volver a abrir ZeusCode: la altura se recuerda.
  4. Achicar mucho la ventana: el editor sigue visible.
- [ ] **Step 4: Commit**: `feat(app): terminal que se agranda, se arrastra y se maximiza`.

### Task 4: UI — tarjeta "Conectar con GitHub"

**Files:**
- Modify: `crates/zeus-app/src/ui/git_panel.rs`, `crates/zeus-app/src/ui/terminal_view.rs`, `crates/zeus-app/src/ui/workspace.rs`, locales

**Interfaces:**
- Consumes: Task 2 (`connect_state`, `*_command`, `RemoteChoice`).
- Produces:
  - `GitPanelEvent::RunInTerminal(String)`.
  - `TerminalView::run_line(&mut self, line: &str, window: &mut Window, cx: &mut Context<Self>)`: si la sesión no existe, la arranca (como `show`); después llama a `send(format!("{line}\r").into_bytes())`.
  - El workspace, al recibir `RunInTerminal`: `show_output = true`, `bottom = Terminal`, crea la terminal si no hay ninguna, y llama a `run_line` en la activa.

**Comportamiento:**
- Botón **Conectar con GitHub** (`git.connect.open`) arriba del panel de Git, siempre visible.
- La tarjeta se abre sola cuando un push, pull o commit fallan con `NotARepo`, `NeedsIdentity`, `NoUpstream` o `AuthFailed`. También reemplaza la vista "Esta carpeta no tiene historial" del 2C: el botón **Activar historial** sigue estando, como paso 1.
- Al abrirse, la tarjeta corre `connect_state` en segundo plano ("Revisando…") y muestra cada paso con:
  - un título y una línea que dice qué es (`git.connect.<paso>.title` y `.why`);
  - el comando en un bloque monoespaciado;
  - los botones **Correr en la terminal** (`git.connect.run`) y **Copiar** (`git.connect.copy`, al portapapeles).
- **Identity:** dos campos (nombre y email), con el comando armado en vivo. El botón Correr queda deshabilitado si alguno está vacío o si el email no tiene `@`. Lleva la misma nota del 2C: "se guarda para todos tus proyectos".
- **Login:** si `gh_installed` es falso, en vez del comando muestra `git.connect.login.no_gh` ("Al hacer Enviar, Git te va a abrir una ventana para iniciar sesión") y un link a `https://cli.github.com`.
- **Remote:** dos opciones:
  - **Crear repo nuevo**: nombre editable, con el nombre de la carpeta por defecto, y la casilla **Público** destildada;
  - **Usar uno que ya existe**: un campo para la URL. Acepta `https://…` o `git@…`; con otra cosa, el botón queda deshabilitado.
- Botón **Revisar de nuevo** (`git.connect.recheck`): vuelve a correr `connect_state`. Se dispara solo 3 s después de mandar un comando a la terminal, y otra vez a los 15 s.
- **`Connected`:** "✓ Conectado a <url>", y la tarjeta se cierra sola a los 3 s.
- [ ] **Step 1: Implementar.** **Step 2: Build + tests + clippy.**
- [ ] **Step 3: Prueba manual en una carpeta de prueba nueva** (nunca en `zeuscode`; el paso Remote se prueba con **Usar uno que ya existe** y una URL falsa, sin crear repos reales):
  1. Una carpeta vacía muestra los 5 pasos, menos Identity y Login si ya están hechos.
  2. **Correr** en Init escribe el comando en la terminal, que se ve y se ejecuta, y la tarjeta se actualiza sola.
  3. Copiar pega el comando exacto en el Bloc de notas.
  4. Un push sin origin muestra el texto nuevo de `no_upstream` y abre la tarjeta en Remote.
  5. Con un repo ya vinculado, muestra "✓ Conectado a …".
- [ ] **Step 4: Commit**: `feat(app): guía Conectar con GitHub con comandos reales`.

### Task 5: UI — Importar config

**Files:**
- Modify: `crates/zeus-app/src/ui/workspace.rs` (menú del tema en `render_status`, ~1245), `crates/zeus-app/src/ui/theme.rs`, locales

**Interfaces:**
- Consumes: Task 1 (`find_sources`, `read_prefs`, `match_theme`, `Settings.font_size`).
- Produces: `theme::apply` también aplica `settings.font_size` a `Theme::mono_font_size`. El valor se acota a `[10, 32]`.

**Comportamiento:**
- En el menú del tema, una entrada **Importar de…** (`import.title`) con un submenú de los editores encontrados. Si no se encontró ninguno: `import.none`, deshabilitada.
- Al elegir uno, una confirmación con lo que va a cambiar (`import.preview`: "Tema: {theme} · Letra: {size}"). Si el tema no coincide con ninguno de los que trae ZeusCode: "Tema: oscuro (no tengo '{hint}')". Botones **Aplicar** y **Cancelar**.
- **Aplicar:** guarda `appearance`, `theme` (el que coincidió o `None`) y `font_size`, y llama a `theme::apply`.
- [ ] **Step 1: Implementar.** **Step 2: Build + tests + clippy.**
- [ ] **Step 3: Prueba manual:**
  1. Importar de Cursor y de Zed en la PC de Juan: se ve lo que se va a cambiar, y Aplicar cambia el tema y la letra del editor y de la terminal.
  2. Cerrar y volver a abrir: se mantiene.
  3. Cursor y Zed no se modificaron (fecha de modificación igual).
- [ ] **Step 4: Commit**: `feat(app): importar tema y letra de otros editores`.

### Task 6: Barra de menú arriba + carpetas recientes (pedido de Juan durante el 2D)

**Files:**
- Modify: `crates/zeus-app/src/model/settings.rs` (`#[serde(default)] pub recent_folders: Vec<String>`), `crates/zeus-app/src/ui/workspace.rs` (`render_menu_bar`, en `render` arriba del `h_resizable`), locales
- Test: `crates/zeus-app/tests/settings.rs`

**Interfaces — Produces:**
- `pub fn push_recent(list: &mut Vec<String>, folder: &str)`: pone `folder` primero, saca el duplicado (comparando sin distinguir mayúsculas y con `\` y `/` iguales) y deja como máximo 8.
- Acción nueva `Quit` (`ctrl-q`). `CloseTab` ya existe; si no tiene atajo, se le agrega `ctrl-w`.

**Comportamiento:**
- La barra tiene 3 botones (**Archivo**, **Ver**, **Git**) con `DropdownMenu`:
  - **Archivo:** Abrir carpeta… · Recientes (sus ítems, filtrando los que ya no existen en disco; si no hay ninguno, "Sin carpetas recientes" deshabilitado) · Guardar · Cerrar pestaña · Salir;
  - **Ver:** Terminal · Maximizar panel de abajo (Task 3) · Importar config de… (Task 5);
  - **Git:** Conectar con GitHub (Task 4).
- Los atajos se muestran al costado de cada ítem.
- `open_folder` llama a `push_recent` y guarda la configuración.
- Salir pasa por el mismo camino que cerrar la ventana, que pregunta si hay cambios sin guardar.

- [ ] **Step 1: Tests** `push_recent_moves_to_front`, `push_recent_dedups_case_and_slashes`, `push_recent_caps_at_8`, `old_file_without_recent_loads`.
- [ ] **Step 2: RED.** **Step 3: Implementar.** **Step 4: GREEN** + clippy.
- [ ] **Step 5: Prueba manual:** abrir dos carpetas con el menú; Recientes las muestra con la última primero; Salir con un archivo sin guardar pregunta antes.
- [ ] **Step 6: Commit**: `feat(app): barra de menú con Archivo, Ver, Git y carpetas recientes`.

### Task 7: Historial clickeable con los cambios y la explicación al pasar el mouse (pedido de Juan)

**Files:**
- Modify: `crates/zeus-git/src/log.rs`, `crates/zeus-git/src/ops.rs`, `crates/zeus-app/src/ui/git_panel.rs`, `crates/zeus-app/src/ui/diff_view.rs`, `crates/zeus-app/src/ui/workspace.rs`, locales
- Test: `crates/zeus-git/tests/parse.rs`, `crates/zeus-git/tests/git.rs`

**Interfaces — Produces:**
- `pub struct CommitFile { pub path: String, pub status: char /* 'A','M','D','R' */, pub added: u32, pub removed: u32 }` (binario → 0/0).
- `pub struct CommitDetail { pub hash: String, pub author: String, pub when: String, pub message: String /* asunto + cuerpo */, pub files: Vec<CommitFile> }`.
- `pub fn parse_numstat(raw: &str) -> Vec<CommitFile>`: entrada de `git show --format= --numstat -z --find-renames` combinada con `--name-status -z`; un rename queda con el path nuevo.
- `pub fn commit_detail(runner, dir, hash) -> Result<CommitDetail, GitError>`: el mensaje sale de `git show -s --format=%B`.
- `pub fn commit_file_diff(runner, dir, hash, path) -> Result<Vec<DiffLine>, GitError>`: `git show <hash> --format= -- <path>` + `parse_diff`.
- `GitPanelEvent::OpenCommit { hash }`. El workspace muestra en el centro una vista `CommitView` (lista de archivos → click → `DiffView`), con **Volver al editor**.
- Hover en cada fila del historial: tooltip con mensaje completo, autor, fecha y "N archivos · +A −R". El detalle se pide al pasar el mouse y queda en caché por hash.

- [ ] **Step 1: Tests** `numstat_counts_and_binary` (`"3\t1\ta.rs\0-\t-\timg.png\0"` → a.rs +3 −1 e img.png 0/0), `numstat_rename_uses_new_path`, y un test real en `git.rs`, `commit_detail_real_repo`: dos commits, el segundo con cuerpo "Arregla X\n\nPorque Y" → `message` contiene "Porque Y" y `files` tiene el archivo con su +/−.
- [ ] **Step 2: RED.** **Step 3: Implementar.** **Step 4: GREEN** + clippy.
- [ ] **Step 5: Prueba manual** en la carpeta de prueba: hover sobre un commit muestra el mensaje completo; click muestra archivos con +/−; click en un archivo muestra el diff; Volver regresa.
- [ ] **Step 6: Commit**: `feat(app): historial clickeable con cambios y explicación al pasar el mouse`.

### Task 8: Seleccionar y copiar en la terminal (pedido de Juan)

**Files:**
- Modify: `crates/zeus-terminal/src/session.rs` (selección sobre `alacritty_terminal::selection::Selection`), `crates/zeus-terminal/src/keys.rs`, `crates/zeus-app/src/ui/terminal_view.rs`
- Test: `crates/zeus-terminal/tests/pure.rs`, `crates/zeus-terminal/tests/session.rs` (o el archivo de tests de sesión existente)

**Interfaces — Produces:**
- `TerminalSession::{start_selection(col: usize, row: usize, kind: SelKind), update_selection(col, row), clear_selection(), selection_text() -> Option<String>}`, con `pub enum SelKind { Simple, Word, Line }` (mapea a `SelectionType::{Simple, Semantic, Lines}`). `row` se mide en filas visibles y el scroll ya se tiene en cuenta.
- `Snapshot` suma `pub selected: Vec<(usize /*row*/, Range<usize> /*cols*/)>` para pintar el resaltado.
- `pub fn copy_intent(ctrl: bool, shift: bool, key: &str, has_selection: bool) -> Option<ClipAction>`, con `ClipAction { Copy, Paste }`:
  - Ctrl+Shift+C → Copy;
  - Ctrl+C con selección → Copy; sin selección → `None`, y sigue como ^C;
  - Ctrl+V y Ctrl+Shift+V → Paste.
- La UI agrega `on_mouse_down`, `on_mouse_move` y `on_mouse_up`, convirtiendo píxeles a celda con `cell` (cantidad de clicks: 1, 2 o 3 → `SelKind`), y un menú contextual Copiar/Pegar. Pegar envía el texto con bracketed paste si el modo está activo.

- [ ] **Step 1: Tests** `copy_intent_rules` (los 5 casos de arriba), `selection_text_simple` (echo "hola mundo", seleccionar cols 0..4 de esa fila → "hola"), `word_selection_picks_word`, `typing_clears_selection`.
- [ ] **Step 2: RED.** **Step 3: Implementar.** **Step 4: GREEN** + clippy.
- [ ] **Step 5: Prueba manual:** arrastrar selecciona y se resalta; Ctrl+C con selección copia y sin selección corta `ping -t`; doble click selecciona una palabra; click derecho Copiar/Pegar; pegar en el Bloc de notas da el texto exacto, con ñ.
- [ ] **Step 6: Commit**: `feat(terminal): seleccionar con el mouse, copiar y pegar`.

---

## Después del 2D
- Actualizar el estado en la memoria y en el vault. Juan prueba la UI a mano y se une `plan-2c` a `main` (2C + 2D juntos).
- **Al final de todo** (decisión de Juan): importar atajos, extensiones, snippets, `tabSize` y la config de la terminal.
