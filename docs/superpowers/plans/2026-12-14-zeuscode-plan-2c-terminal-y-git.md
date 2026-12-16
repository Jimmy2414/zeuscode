# ZeusCode — Plan 2C: terminal Bash y panel de Git

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** una **terminal Bash integrada** abajo del editor y un **panel de Git** a la izquierda (cambios, diff por archivo, stage, commit, push, pull e historial), sin salir de ZeusCode.

**Architecture:**
- **`zeus-terminal`** (crate nuevo): una sesión de terminal sobre `alacritty_terminal` 0.26. Ese crate trae el parser VT, la grilla con scrollback y su propio PTY con **ConPTY** en Windows, así que no hace falta `portable-pty` (ver la regla de la Task 4). Un hilo lee el PTY y otro escribe (H-75). La UI solo pide una "foto" de las filas visibles y la dibuja como texto con estilos.
- **`zeus-git`** (ya existe desde el Plan 1, se amplía): corre el binario `git` a través de `CommandRunner` (`zeus-core`) y parsea su salida en formatos estables (`status --porcelain=v2 -z`, `log` con separadores y `diff`). Nunca maneja credenciales: push y pull usan el Git Credential Manager de Git for Windows, que abre su propia ventana.
- **UI:**
  - abajo, pestañas **Salida | Terminal** (la terminal arranca recién la primera vez que se abre);
  - a la izquierda, pestañas **Archivos | Git (n)**;
  - el diff de un archivo se muestra en el centro, en lugar del editor, con un botón para volver.

**Tech Stack:** Rust, `alacritty_terminal` 0.26.0 (Apache-2.0), `gpui-kit` (rev `8a76aa0…`) y el binario `git` (Git for Windows 2.x, que también trae Bash).

**Spec:** `docs/superpowers/specs/2026-12-14-zeuscode-design.md`:
- §6.1: la terminal va abajo y Git es una pestaña de la izquierda;
- §6.2: crates `zeus-terminal` y `zeus-git`;
- §6.3: "Terminal Bash integrada" y "Panel de Git: cambios, diff por archivo, commit, push, pull e historial simple";
- §5.1: carpeta sin Git → "Activar historial".

## Global Constraints

- Build y tests **solo** con `script\build.cmd` y `script\test.cmd` (H-66).
- Los procesos hijos no abren consolas (`no_console_window`), se detienen con `taskkill /T` (H-72) y se cierran al salir de ZeusCode. La terminal y cada comando de git aparecen en el monitor de consumo mientras corren.
- **Nada bloquea el hilo de la UI:** lectura y escritura del PTY en hilos propios (H-75); cada comando de git corre en segundo plano.
- El proceso de ZeusCode sigue por debajo de 300 MB. La terminal no existe hasta que se abre la pestaña.
- Todo texto visible pasa por `t`/`tf` (`zeus-core/locales/{es,en}.toml`).
- **Git nunca espera una contraseña en stdin:**
  - todo comando corre con `GIT_TERMINAL_PROMPT=0` y `LC_ALL=C`, para que los mensajes salgan en inglés y se puedan reconocer;
  - ZeusCode nunca lee, guarda ni loguea tokens o contraseñas.
- Rutas con espacios, `ñ` y tildes funcionan en status, diff, stage y commit (se usa `-z` y se pasan como argumentos, nunca armando un string de shell).
- Shell por defecto: `<Git>\bin\bash.exe --login -i` (el de `bin\`, no el de `usr\bin\`, porque ese no arma el entorno). Si no hay Git, usa `powershell.exe`, y la pestaña lo dice una vez.

## Review Focus

1. **Salida enorme o muy rápida en la terminal** (`yes`, `npm install`, `cat` de un archivo grande): la UI no se traba. El repintado se limita a unos 60 por segundo y la lectura va en otro hilo. → test en Task 4 (`flood_does_not_block_writer`).
2. **ñ, tildes y emojis en la terminal**, tanto al escribirlos como en la salida: se ven bien y el cursor queda en la columna correcta, aunque un emoji ocupe 2 celdas. → tests en Tasks 3 y 4.
3. **Push o pull sin red o pidiendo credenciales**: nunca se cuelga. El botón queda en "Enviando…" con **Cancelar**, y al fallar muestra un mensaje claro. → tests en Tasks 1 y 2 (`explain`, `GIT_TERMINAL_PROMPT`).
4. **Rutas raras en git**: espacios, `ñ`, renombres y archivos en conflicto. → test en Task 1.
5. **Estados de repo poco comunes**: no es un repo, repo sin commits todavía, HEAD separado, rama sin remoto, y commit sin nombre ni email configurados. → tests en Tasks 1 y 2.

---

### Task 1: Git — leer log, diff y errores (amplía `zeus-git` del Plan 1)

`zeus-git` ya existe (Plan 1): `status`, `parse_status_v2`, `is_repo`, `activate_history`, `stage`, `commit`, `push`, `pull`, `GitError { Tool, IdentityMissing, Failed(String) }`, `FileChange { path, staged, state: FileState }`, `RepoStatus { branch, ahead, behind, changes }`. Se respetan esos nombres y el estilo de funciones libres `fn x(runner: &dyn CommandRunner, dir: &Path, ..)`.

**Files:**
- Create: `crates/zeus-git/src/log.rs`, `crates/zeus-git/src/diff.rs`, `crates/zeus-git/src/explain.rs`
- Modify: `crates/zeus-git/src/lib.rs` (exports), `crates/zeus-git/src/status.rs` (campos `upstream: Option<String>` y `unborn: bool` en `RepoStatus`)
- Test: `crates/zeus-git/tests/parse.rs`

**Interfaces — Produces:**
- `parse_log(raw: &str) -> Vec<Commit>` para `git log --format=%h%x1f%an%x1f%ar%x1f%s%x1e -n 50`; `Commit { hash, author, when, subject }`.
- `parse_diff(raw: &str) -> Vec<DiffLine>`; `DiffLine { kind: DiffKind, text: String, old_no: Option<u32>, new_no: Option<u32> }`; `DiffKind { Meta, Hunk, Context, Added, Removed }`.
- `explain(stderr: &str) -> Option<GitProblem>`; `GitProblem { NotARepo, NoUpstream, AuthFailed, Offline, NothingToCommit, NeedsIdentity, PullConflict, Rejected }`.
- `RepoStatus` gana `upstream` (de `# branch.upstream`) y `unborn` (`# branch.oid (initial)`).

- [ ] **Step 1: Tests**
  - `status_reads_upstream_and_unborn`.
  - `log_splits_on_separators`: dos commits, uno con `|` y `ñ` en el asunto.
  - `diff_numbers_lines`: hunk `@@ -3,2 +3,3 @@` con contexto, una quitada y dos agregadas → `old_no`/`new_no` avanzan bien; `\ No newline at end of file` es `Meta`.
  - `explain_known_errors`: un stderr real por cada `GitProblem` (`"has no upstream branch"` → `NoUpstream`, `"Please tell me who you are"` → `NeedsIdentity`, `"Could not resolve host"` → `Offline`, `"Authentication failed"` / `"terminal prompts disabled"` → `AuthFailed`, `"Not possible to fast-forward"` → `PullConflict`, `"[rejected]"` → `Rejected`, `"not a git repository"` → `NotARepo`, `"nothing to commit"` → `NothingToCommit`); un texto desconocido da `None`.
- [ ] **Step 2: RED**: `script\build.cmd test --release -p zeus-git --test parse`.
- [ ] **Step 3: Implementar** (funciones puras, sin dependencias nuevas). **Step 4: GREEN.**
- [ ] **Step 5: Commit**: `feat(git): leer log, diff y errores de git`.

### Task 2: Git — comandos nuevos y entorno seguro

**Files:**
- Modify: `crates/zeus-git/src/ops.rs`, `crates/zeus-core/src/runner.rs` (si hace falta entorno)
- Test: `crates/zeus-git/tests/git.rs` (se agregan tests; los 11 existentes siguen pasando)

**Interfaces — Produces** (mismo estilo que `ops.rs`):
- `diff(runner, dir, path, staged: bool) -> Result<Vec<DiffLine>, GitError>`; un archivo sin seguimiento usa `diff --no-index -- /dev/null <path>` (sale con código 1 cuando hay diferencias: no es error).
- `log(runner, dir, n) -> Result<Vec<Commit>, GitError>`; repo sin commits → lista vacía.
- `unstage(runner, dir, paths)` → `restore --staged -- <paths>`; repo sin commits → `rm --cached -- <paths>`.
- `set_identity(runner, dir, name, email)` → `config --global user.name/user.email`.
- `push`: sin upstream y con remoto `origin` → `push -u origin <rama>`; sin `origin` → `Err(GitError::Problem(NoUpstream, ..))`.
- `commit` con mensaje vacío o solo espacios → `Err(GitError::EmptyMessage)` sin llamar a git.
- `GitError` gana `Problem(GitProblem, String)` y `EmptyMessage`; `git_ok` pasa el stderr por `explain` y devuelve `Problem` cuando lo reconoce, si no `Failed`. Textos `git.problem.*` y `git.empty_message` en los locales.
- Todo comando de git corre con `GIT_TERMINAL_PROMPT=0` y `LC_ALL=C`. Si `CommandRunner` no acepta entorno: agregar `fn run_env(&self, program, args, cwd, env: &[(&str, &str)])` con implementación por defecto que llama a `run`, más la real en `SystemRunner` y el registro en `FakeRunner` (se ledgera como `Ruling:`).
- **Cancelar**: push y pull se lanzan de forma que la UI pueda matar el proceso (`spawn` + `kill_tree`); si `CommandRunner` no lo permite, la Task 6 los corre con `std::process::Command` directo y `no_console_window`, mismo entorno (`Ruling:`).

- [ ] **Step 1: Tests**
  - `git_runs_without_prompts` (con `FakeRunner`): el entorno de cada llamada incluye `GIT_TERMINAL_PROMPT=0`.
  - `empty_commit_message_is_rejected`: no llama a git.
  - `diff_log_and_unstage_on_real_repo` (git real; se saltea si falta git): commit inicial → modificar → `diff(.., false)` tiene una `Added`; `stage` + `unstage` deja el archivo sin preparar; `log(10)` tiene 1 commit; un archivo nuevo `mi archivo ñ.txt` da diff con `--no-index`.
  - `log_of_unborn_repo_is_empty`.
  - `push_without_remote_explains`: `Problem(NoUpstream, _)`.
- [ ] **Step 2: RED.** **Step 3: Implementar.** **Step 4: GREEN**: `script\build.cmd test --release -p zeus-git` y `script\test.cmd` (el cambio en `zeus-core` toca a todos).
- [ ] **Step 5: Commit**: `feat(git): diff, log, unstage, identidad y git sin preguntas`.

### Task 3: Terminal — partes puras

**Files:**
- Create: `crates/zeus-terminal/Cargo.toml`, `crates/zeus-terminal/src/lib.rs`, `crates/zeus-terminal/src/keys.rs`, `crates/zeus-terminal/src/shell.rs`, `crates/zeus-terminal/src/style.rs`
- Test: `crates/zeus-terminal/tests/pure.rs`

**Interfaces:**
- Produces:
  - `find_shell(git_dirs: &[PathBuf], path_env: Option<&OsStr>) -> Shell`, con `Shell { program: PathBuf, args: Vec<String>, is_bash: bool }`. Busca `<dir>\bin\bash.exe` en los `git_dirs`; después, el `git.exe` del `PATH` en `<..>\cmd\git.exe` → `<..>\bin\bash.exe`; si no encuentra nada, usa `powershell.exe -NoLogo`.
  - `key_to_bytes(key: &str, ctrl: bool, alt: bool, shift: bool, key_char: Option<&str>, app_cursor: bool) -> Option<Vec<u8>>`. Mapeo:
    - `enter` → `\r`; `backspace` → `\x7f`; `tab` → `\t`; `escape` → `\x1b`;
    - flechas → `\x1b[A..D`, o `\x1bOA..D` con `app_cursor`;
    - `home`/`end`/`delete`/`pageup`/`pagedown` → sus secuencias VT;
    - `ctrl` + letra → byte de control (`ctrl+c` → `\x03`);
    - `alt` + carácter → `\x1b` + el carácter;
    - si no, los bytes UTF-8 de `key_char`.
  - `fit(width_px: f32, height_px: f32, cell_w: f32, cell_h: f32) -> (u16 /*cols*/, u16 /*rows*/)`, con mínimo 2×1.
  - `runs(cells: &[Cell]) -> (String, Vec<(Range<usize> /*bytes*/, CellStyle)>)`. Junta las celdas vecinas que tienen el mismo estilo y saltea la celda "espaciadora" de los caracteres anchos. Usa `Cell { ch: char, wide_spacer: bool, style: CellStyle }` y `CellStyle { fg: Rgb, bg: Rgb, bold: bool, italic: bool, underline: bool, inverse: bool }`.
- [ ] **Step 1: Tests**
  - `finds_git_bash_in_bin_not_usr_bin`: arma una `TempDir` con `Git\bin\bash.exe` y `Git\usr\bin\bash.exe` y espera `bin`. Sin Git, espera powershell.
  - `keys_encode`: `ctrl+c`, `enter`, flecha arriba con y sin `app_cursor`, `alt+b`, `ñ` (2 bytes UTF-8) y `😀`.
  - `fit_rounds_down_with_minimum`.
  - `runs_merge_same_style_and_skip_wide_spacers`: `"a😀b"`, donde 😀 ocupa 2 celdas, da el texto `"a😀b"` y los rangos en bytes correctos.
- [ ] **Step 2: RED.** **Step 3: Implementar.** **Step 4: GREEN**, con `script\build.cmd test --release -p zeus-terminal --test pure`.
- [ ] **Step 5: Commit**: `feat(terminal): teclas, shell y estilos de la terminal`.

### Task 4: Terminal — sesión con ConPTY

**Files:**
- Create: `crates/zeus-terminal/src/session.rs`
- Test: `crates/zeus-terminal/tests/session.rs`

**Interfaces:**
- Consumes: Task 3; `alacritty_terminal = "0.26.0"`.
- Produces: `TerminalSession`.
  - `spawn(shell: &Shell, cwd: &Path, cols: u16, rows: u16) -> Result<TerminalSession, String>`. Usa `alacritty_terminal::tty::new` (ConPTY) con `TERM=xterm-256color` y `LANG=C.UTF-8`, más `EventLoop::spawn`.
  - `write(&self, bytes: Vec<u8>)`. No bloquea, porque va por el canal del `EventLoop`.
  - `resize(cols, rows)`.
  - `snapshot(&self) -> Snapshot { rows: Vec<Vec<Cell>>, cursor: (u16, u16), cursor_visible: bool, app_cursor: bool, title: Option<String> }`. Copia solo la parte visible, con el desplazamiento aplicado.
  - `scroll(lines: i32)`.
  - `take_dirty(&self) -> bool`: hay salida nueva desde la última foto (lo marca el `EventListener` con `Wakeup`).
  - `exited(&self) -> bool`.
  - `pid(&self) -> u32`.
  - `kill(self)` → `kill_tree`.
  - Los colores del tema llegan por `set_palette(Palette)`. La paleta ANSI por defecto es la de 16 colores de xterm.
- [ ] **Step 1: Tests de integración** (se saltean si `find_shell` no encuentra bash):
  - `echo_round_trip`: escribe `echo hola ñ\r` y, en menos de 10 s, alguna fila de `snapshot` contiene `hola ñ`.
  - `wide_char_takes_two_cells`: `printf '😀x\n'` → en esa fila, `x` está en la columna 2.
  - `resize_changes_columns`: `resize(40, 10)` → `tput cols` imprime `40`.
  - `flood_does_not_block_writer`: corre `yes | head -c 5000000`; mientras corre, `write` vuelve en menos de 50 ms. Al terminar, `echo fin` aparece.
  - `exit_is_reported`: `exit\r` → `exited()` es true en menos de 5 s.
- [ ] **Step 2: RED.** **Step 3: Implementar.** **Ruling** que hay que anotar en el ledger: se usa el PTY de `alacritty_terminal` en vez de `portable-pty` (el diseño §6.2 nombra `portable-pty`, pero la intención es ConPTY, y así hay una dependencia menos). Si la API de 0.26 difiere de lo que supone este plan, se ajusta la implementación y se anota otro `Ruling:`; la interfaz de `TerminalSession` se mantiene.
- [ ] **Step 4: GREEN**, con `script\build.cmd test --release -p zeus-terminal`.
- [ ] **Step 5: Commit**: `feat(terminal): sesión Bash con ConPTY`.

### Task 5: UI — pestaña Terminal

**Files:**
- Create: `crates/zeus-app/src/ui/terminal_view.rs`
- Modify: `crates/zeus-app/src/ui/workspace.rs` (panel de abajo con pestañas, atajo y monitor), `crates/zeus-app/src/main.rs` (atajo), locales

**Interfaces:**
- Consumes: Tasks 3 y 4.
- Produces: `TerminalView`, una entidad GPUI con `FocusHandle`.
  - **Dibujo:** una fila por línea con `StyledText` en fuente monoespaciada, colores de los `runs` y cursor como celda invertida. Repinta cuando `take_dirty()` da true, revisándolo cada 16 ms mientras la pestaña está visible. Si no está visible, no revisa.
  - **Teclado:** con foco, todas las teclas van al shell con `key_to_bytes`, salvo `Ctrl+\`` (mostrar/ocultar la terminal), `Ctrl+Shift+V` (pegar del portapapeles) y `Ctrl+Shift+C` (copiar las filas visibles: en 2C no hay selección con el mouse, ver no-objetivos).
  - La rueda del mouse hace scroll. Al cambiar el tamaño del panel se llama a `fit` y después a `resize`.
  - **Ciclo de vida:**
    - la sesión arranca la primera vez que se abre la pestaña, en la carpeta abierta;
    - si el shell termina, muestra "La terminal terminó · Enter para abrir otra";
    - `Workspace::shutdown` la mata;
    - en el monitor de consumo aparece como fila **"Terminal"**, con Detener.
- **Nuevos textos:** `terminal.title`, `terminal.exited`, `terminal.no_bash`, `panel.output` y `usage.terminal`.
- [ ] **Step 1: Implementar.** **Step 2: Build, tests y clippy** (`script\test.cmd`; `script\build.cmd clippy --release --workspace --all-targets -- -D warnings`).
- [ ] **Step 3: Prueba manual:**
  1. `Ctrl+\`` abre la terminal en la carpeta del proyecto: `pwd` lo confirma.
  2. `ls --color`, `git log --oneline` y `npm -v` funcionan y se ven en color.
  3. Escribir `echo ñandú 😀` muestra bien los caracteres.
  4. `Ctrl+C` corta un `ping -t localhost` (o `sleep 100`).
  5. Si `yes` corre 5 s, la ventana sigue respondiendo y `Ctrl+C` lo corta.
  6. Achicar el panel: `tput cols` cambia.
  7. Cerrar ZeusCode no deja procesos `bash` colgados.
- [ ] **Step 4: Commit**: `feat(app): terminal Bash integrada`.

### Task 6: UI — panel de Git

**Files:**
- Create: `crates/zeus-app/src/ui/git_panel.rs`, `crates/zeus-app/src/ui/diff_view.rs`
- Modify: `crates/zeus-app/src/ui/workspace.rs` (pestañas de la izquierda y centro alternable), locales

**Interfaces:**
- Consumes: Task 2.
- Produces:
  - **Pestañas de la izquierda: Archivos | Git (n)**, donde `n` es la cantidad de archivos cambiados. El status se refresca:
    - al abrir la carpeta;
    - al guardar;
    - después de cada acción de git;
    - cada 5 s en segundo plano si la carpeta es un repo.
  - **Panel Git:**
    - rama y `↑ahead ↓behind`;
    - dos grupos, **Preparados** y **Cambios**; cada archivo tiene un ícono de tipo y botones **+/−** (stage/unstage), y los grupos tienen "todos";
    - caja de mensaje y botón **Commit** (deshabilitado sin mensaje o sin nada preparado);
    - botones **Traer (pull)** y **Enviar (push)**. Mientras corren muestran "Trayendo…" o "Enviando…" con **Cancelar** (mata el árbol del proceso);
    - **Historial**: los últimos 50 commits (hash, asunto, autor y hace cuánto).
  - **Diff:** al hacer click en un archivo, el centro muestra el `DiffView`:
    - líneas numeradas, verde para las agregadas y rojo para las quitadas;
    - título "Cambios en <archivo>" y botón **Volver al editor**;
    - un archivo binario o de más de 5000 líneas muestra un aviso en lugar del diff.
  - **Carpeta sin Git:** el panel dice "Esta carpeta no tiene historial" y tiene un botón **Activar historial**, que corre `init` y abre el commit inicial ya con mensaje sugerido "Primer commit".
  - **Errores:** cada `GitProblem` se muestra en la barra con su texto (`git.problem.*`).
    - `NeedsIdentity` abre un mini formulario con nombre y email. Antes de escribir la configuración global, aclara: "Esto se guarda en tu configuración de Git para todos tus proyectos". Recién al aceptar se llama a `set_identity`.
- **Nuevos textos:** `git.*` (title, staged, changes, commit, commit_placeholder, push, pull, pushing, pulling, cancel, history, no_repo, init, back_to_editor, binary, too_big, identity_title, identity_note) y `git.problem.*` (uno por cada `GitProblem`).
- [ ] **Step 1: Implementar.** **Step 2: Build, tests y clippy.**
- [ ] **Step 3: Prueba manual** en una copia de prueba de `zeuscode` (nunca en el repo real), o en una carpeta nueva:
  1. Una carpeta sin Git muestra **Activar historial**, que hace `init` y el primer commit.
  2. Editar y guardar un archivo → aparece en Cambios con `Git (1)`.
  3. El diff muestra la línea en verde, y **Volver** regresa al editor.
  4. `+` lo prepara → Commit con un mensaje → el historial lo muestra.
  5. Un archivo `mi archivo ñ.txt` funciona en todo el ciclo.
  6. Push sin remoto muestra el mensaje claro de NoUpstream, sin colgarse.
  7. Push a un remoto que no existe (`git remote add origin https://example.invalid/x.git`) muestra Offline o AuthFailed en menos de 30 s, o se cancela con **Cancelar**.
- [ ] **Step 4: Commit**: `feat(app): panel de Git con diff, commit, push y pull`.

### Task 7: Barra de abajo según el proyecto (pedido de Juan durante el 2C)

**Files:**
- Modify: `crates/zeus-app/src/model/run.rs` (o un `model/bar.rs` nuevo), `crates/zeus-app/src/ui/workspace.rs` (`render_status`), locales
- Test: `crates/zeus-app/tests/bar.rs`

**Interfaces — Produces:**
- `bar_items(kind: ProjectKind, scripts: &[String]) -> BarLayout`, con `BarLayout { run_label_key, show_board: bool, show_serial: bool, scripts: Vec<String> }`.
- `package_scripts(package_json: &str) -> Vec<String>`: orden `dev`, `start`, después el resto alfabético.
- `dev_url(output_line: &str) -> Option<String>`: reconoce `http://localhost:3000`, `Local:   http://localhost:5173/` (Next/Vite).

**Comportamiento:**
- Sketch: igual que hoy.
- Node: ▶ **Ejecutar** + selector de script, sin placa/puerto/serie/baudios; mientras corre, **Detener** y el link `localhost:PUERTO` que abre el navegador.
- Other: sin ▶ ni placa; solo ⚡ y tema.

- [ ] **Step 1: Tests** `sketch_shows_board_and_serial`, `node_hides_board_and_lists_scripts`, `other_has_no_run`, `scripts_order_dev_first`, `dev_url_from_next_and_vite`.
- [ ] **Step 2: RED.** **Step 3: Implementar.** **Step 4: GREEN** + `script\test.cmd` + clippy.
- [ ] **Step 5: Prueba manual** (con permiso de Juan para usar mouse y teclado): carpeta `.ino`, carpeta Next y carpeta vacía.
- [ ] **Step 6: Commit**: `feat(app): barra de abajo según el tipo de proyecto`.

---

## No-objetivos de 2C (quedan anotados para después)

- Selección de texto con el mouse en la terminal, más de una terminal y división de paneles.
- Ramas: crear, cambiar o mergear desde el panel (por ahora se hace desde la terminal).
- Resolver conflictos de forma visual: el panel los marca y sugiere resolverlos en el editor o en la terminal.
- Asistente de PR (Etapa 3, §6.5).
- Job Object para que el programa del usuario no quede huérfano si ZeusCode muere de golpe: va al Plan 3 (instalador y endurecimiento). Viene de la revisión del 2B.
