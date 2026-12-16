# ZeusCode — Plan 2E: arreglos, buscar, paleta, nuevo proyecto, console.log en línea y Mapa (diseño)

Fecha: 2026-12-14 · Pedido de Juan: "la B, la C y el 2E, todo en uno solo". Rama nueva `plan-2e` desde `main` (a976e07).

## 1. Intención
ZeusCode tiene que **enseñar sin mandar a Google** y sentirse completo para el día a día. Juan pidió seis cosas:
- buscar en el archivo y en el proyecto;
- una paleta de comandos;
- crear un proyecto Next o React sin salir de ZeusCode;
- ver lo que imprime cada `console.log` **al lado de la línea, en vivo, tal cual Quokka**;
- reorganizar carpetas arrastrándolas, sin romper los imports;
- y cerrar los arreglos chicos que quedaron del 2D.

## 2. Objetivos, no-objetivos y anti-objetivos
**Objetivos:** las seis piezas de abajo (A a F), cada una con tests y en la misma rama.

**No-objetivos (quedan para después, decisión de Juan):**
- `console.log` de **client components** (navegador) → **al final de todo**. El camino elegido para entonces: ZeusCode abre su propio navegador con el puerto de depuración y escucha `Runtime.consoleAPICalled` con source maps.
- `Serial.println` en línea para Arduino → no hace falta.
- Asistente de arquitectura en el centro → etapa 3 (necesita las plantillas de arquitecturas).
- Importar atajos, extensiones y snippets → al final de todo.

**Anti-objetivos (sería un fracaso aunque funcione):**
- Modificar el proyecto del usuario para que el `console.log` ande, por ejemplo agregándole scripts o dependencias.
- Mover carpetas y dejar imports rotos sin avisar, o sin poder deshacer.
- Que la búsqueda en el proyecto o el `console.log` en vivo traben la UI.

## 3. Restricciones
- Las mismas de siempre: build y tests solo con `script\build.cmd` y `script\test.cmd`; nada bloquea el hilo de la UI (H-75); todo texto pasa por `t`/`tf`; RAM de ZeusCode < 300 MB; nunca se manejan tokens.
- Los procesos hijos se detienen con `taskkill /T` y desde ahora también quedan dentro de un **Job Object**.
- El editor es `gpui-component` (rev `8a76aa0`), que ya trae `InlayHintProvider` (texto al final de una línea) y un `SearchPanel` (Ctrl+F).

## 4. Enfoques considerados
- **`console.log` del servidor:**
  - (1) un gancho de node por `NODE_OPTIONS` que escribe NDJSON a un archivo que ZeusCode lee en vivo. **Elegido:** no toca el proyecto y lo heredan los hijos, incluido `next dev`.
  - (2) un canal TCP: más piezas y no aporta nada.
  - (3) parsear la salida de texto: no sabe de qué línea vino cada log.
- **`console.log` del navegador:** se eligió que ZeusCode abra su propio navegador (CDP). Diferido por Juan.
- **Búsqueda en el proyecto:** recorrer las carpetas en Rust con el crate `ignore` (respeta `.gitignore`), en segundo plano. **Elegido:** anda sin Git y sin herramientas externas. Descartado `git grep`: no anda en carpetas sin Git.
- **Mapa:** una vista alternativa del panel izquierdo, con el árbol de carpetas que se arrastran. **Elegido.** Descartado un panel aparte: Juan pidió que se vea normal y que el Mapa sea una opción.

## 5. Diseño

### A. Arreglos chicos (los que quedaron del 2D)
1. **Commits de merge:** `commit_detail` usa `--diff-merges=first-parent`, así se ven los archivos contra el primer padre.
2. **Diff de un renombrado:** `CommitFile` suma `old_path: Option<String>`, y `commit_file_diff` pasa los dos paths para que git detecte el rename.
3. **`gh` recién instalado:** el texto `git.connect.login.no_gh` agrega "Después de instalarlo, reiniciá ZeusCode". Además, el PATH de la máquina y del usuario se relee del registro al tocar **Revisar de nuevo**.
4. **"Activar historial" en una carpeta vacía:** si no hay archivos, crea un `README.md` con el nombre de la carpeta antes del primer commit, y lo dice.
5. **Procesos huérfanos:** cada proceso que lanza ZeusCode (▶, dev servers, LSP, terminal, git remoto) entra en un Job Object con `KILL_ON_JOB_CLOSE`. Si ZeusCode muere de golpe, Windows los cierra.
6. **Test inestable** `flood_does_not_block_writer`: la espera final pasa de 60 a 180 s. La aserción de no bloqueo no cambia.

### B. Buscar
- **En el archivo (Ctrl+F):** se activa el `SearchPanel` del editor (buscar, anterior y siguiente, reemplazar, mayúsculas, palabra entera).
- **En el proyecto (Ctrl+Shift+F):** una pestaña **Buscar** a la izquierda, junto a Archivos y Git, con un campo y las opciones *Mayúsculas*, *Palabra entera* y *Regex*.
  - Los resultados se agrupan por archivo, con el número de línea y la línea con la coincidencia resaltada. Al hacer click se abre el archivo en esa línea.
  - Corre en segundo plano y se cancela si se escribe otra cosa (con un debounce de 250 ms).
  - Se salta lo que ignora `.gitignore`, más `node_modules`, `.git`, `target`, `.next`, `dist` y los binarios.
  - Corta en 2000 coincidencias y avisa "Mostrando las primeras 2000".

### C. Paleta de comandos (Ctrl+Shift+P)
- Es un cuadro arriba al centro, con búsqueda difusa sobre **todos** los comandos de ZeusCode: abrir carpeta, recientes, guardar, terminal, maximizar, Conectar con GitHub, importar config, buscar en el proyecto, nuevo proyecto, ver mapa, tema claro u oscuro, ▶ correr.
- Cada comando muestra su atajo si tiene.
- Es una sola **lista de comandos** (id, texto y acción), y de ella salen también el menú de arriba y los atajos. Así, sumar una opción nueva es agregar una entrada.
- El menú de arriba suma **Archivo → Nuevo proyecto…** y **Ver → Buscar en el proyecto / Mapa / Paleta de comandos**.

### D. Nuevo proyecto (Next.js o React con Vite)
- Desde **Archivo → Nuevo proyecto…** o desde la paleta. Se abre un formulario en el centro:
  - tipo: **Next.js** o **React (Vite)**;
  - nombre: valida minúsculas, números y guiones, y que la carpeta no exista;
  - carpeta padre, que por defecto es la del último proyecto abierto o Documentos;
  - casillas: **TypeScript** (sí), **Tailwind** (sí), **ESLint** (sí), y solo para Next, **App Router** (sí) y **carpeta src/** (no).
- Muestra **el comando real** que va a correr, para aprender:
  - Next: `npx --yes create-next-app@latest <nombre> --ts|--js --tailwind|--no-tailwind --eslint|--no-eslint --app|--no-app --src-dir|--no-src-dir --use-npm --import-alias "@/*" --yes`;
  - Vite: `npm create vite@latest <nombre> -- --template react-ts|react`, y después `npm install`. Con Tailwind, además `npm install tailwindcss @tailwindcss/vite` y la configuración mínima.
- **Crear:** corre en el panel de salida, con **Cancelar**. Al terminar bien, abre la carpeta nueva. Si falla, muestra el error y no abre nada.
- Sin Node instalado, explica que hace falta Node (link a nodejs.org) y no corre nada.
- **Si ▶ está corriendo algo** *(decisión mía)*: **Crear** queda deshabilitado, con el texto "Detené el programa que está corriendo para crear el proyecto". El panel de salida sigue mostrando un proceso a la vez, así que no hace falta rehacerlo.

### E. `console.log` en línea, en vivo (servidor)
- Cuando ▶ corre `node`, `npx tsx` o `npm run <script>`, ZeusCode agrega al entorno `NODE_OPTIONS=--enable-source-maps --require "<ZeusCode>\zeus-console.cjs"` (sumado a lo que ya hubiera) y `ZEUS_CONSOLE_FILE=<archivo temporal de esa corrida>`.
- `zeus-console.cjs` lo genera ZeusCode en `%LOCALAPPDATA%\ZeusCode\tools\`. Envuelve `console.log`, `info`, `warn`, `error` y `debug`:
  - toma el primer marco de la pila que no sea el gancho ni `node:internal`, ya mapeado con source maps;
  - escribe una línea NDJSON `{file, line, level, text}` con `fs.appendFileSync`;
  - formatea `text` como lo hace node (`util.format`) y lo corta en 200 caracteres;
  - llama al console original, así la salida normal no cambia.
- ZeusCode lee ese archivo en segundo plano cada 100 ms, desde la última posición. Guarda **el último valor por (archivo, línea)**, con un contador si se repite (`×3`).
- **Dibujo:** un `InlayHintProvider` en el editor pone al final de la línea un texto tenue `  // → <texto>`. Si es `console.error`, empieza con `✖`; si es `warn`, con `⚠`. Solo se muestra en el archivo abierto, si su ruta coincide con la del log.
- **Cuándo se borran:** al volver a correr ▶ y al editar esa línea. Al **detener** el programa **quedan visibles** hasta la próxima corrida, como en Quokka. *(Decisión mía; resuelve una contradicción del borrador.)*
- **Qué corridas llevan el gancho** *(decisión mía)*: `node archivo`, `tsx archivo` y los scripts `dev`, `start` y `serve*` del `package.json`. Los demás (`build`, `test`, `lint`, etc.) corren sin el gancho, para no meter ruido ni romper herramientas que limitan `NODE_OPTIONS`.
- **Criterio de aceptación:** tiene que andar con `node`, con `tsx` y con los **server components de `next dev`** (pedido explícito de Juan), tanto con Turbopack (el que usa Next por defecto) como con webpack. Con webpack, la pila puede traer rutas como `webpack-internal:///(rsc)/./app/page.tsx`, y con Turbopack, `[project]/app/page.tsx` o rutas de chunks ya mapeadas. Una función pura `normalize_frame(path, project_root) -> Option<PathBuf>` las convierte a la ruta real del archivo. Tiene tests con ejemplos de las dos formas, y se prueba a mano con una app Next real creada con D. *(Decisión mía sobre cómo cumplirlo.)*

### F. Mapa (opcional) que se reorganiza
- El panel izquierdo sigue mostrando **Archivos** como siempre. Un botón **Ver mapa**, en el encabezado del panel, en **Ver → Mapa** y en la paleta, cambia a la vista Mapa, y **Ver archivos** vuelve. La vista elegida se recuerda en `settings.toml` (`left_view`).
- **Vista Mapa:** solo carpetas, como árbol con ramas e hijos, y la cantidad de archivos de cada una. Se ocultan las mismas carpetas que ignora la búsqueda.
- **Arrastrar una carpeta** sobre otra → **Mover**:
  1. ZeusCode calcula qué imports cambian:
     - JS/TS: le pide a `typescript-language-server` `workspace/willRenameFiles` (lo que usa VS Code) y recibe un `WorkspaceEdit`;
     - Arduino (`#include "…"` relativos): búsqueda simple de rutas relativas.
  2. Muestra la lista "Voy a mover X y actualizar N archivos" con cada archivo y **Mover** o **Cancelar**.
  3. Al aceptar, aplica los cambios a los archivos, mueve la carpeta y refresca Archivos, Mapa y Git.
  4. **Deshacer** (un botón por 30 s, y en la paleta) invierte el último movimiento: vuelve la carpeta y restaura el contenido anterior de los archivos tocados, guardado en memoria.
- **Si no se pueden calcular los imports** *(decisión mía)*: puede pasar porque el servidor de TS no está, está arrancando o no soporta `willRenameFiles`, o porque hay referencias que no ve (CSS, rutas en strings). En ese caso **no se mueve en silencio**: la lista dice qué no se pudo revisar, y el botón pasa a **Mover sin actualizar imports**, con un aviso en rojo. **Cancelar** es el botón por defecto. Antes, ZeusCode espera hasta 10 s a que arranque el servidor de TS.
- **Deshacer** *(decisión mía)*: vale para el **último** movimiento, hasta el próximo. El botón se ve 30 s y la entrada de la paleta dura hasta el próximo movimiento. Si un archivo tocado cambió después del movimiento (por una edición o en el disco), **ese archivo no se pisa**: se deshace el resto y se avisa cuáles quedaron como estaban.
- Si hay archivos sin guardar, se guardan antes, o se avisa. No se puede mover una carpeta dentro de sí misma. Si el destino ya tiene una carpeta con ese nombre, no se mueve y se avisa.

## 6. Lo que queda para el builder
- El crate de búsqueda difusa de la paleta (por ejemplo `nucleo-matcher` o uno simple propio).
- El crate de búsqueda (`ignore` + `regex`).
- Cómo se registra el Job Object (crate `windows` o `win32job`).
- El formato del aviso de deshacer.
- El orden exacto de las tareas, siempre que A vaya primero y F última.
