# ZeusCode — Documento de diseño

Fecha: 2026-12-14 · Autor: Juan I. Muñoz · Estado: borrador para aprobar

## 1. Intención (el porqué)

ZeusCode es un editor de código **propio, gratis y de código abierto**, para uso personal de Juan y para **regalar a estudiantes y makers**.

Junta lo mejor de tres herramientas:
- **Zed:** velocidad y poca RAM.
- **VS Code:** todo integrado y cómodo.
- **T3 Code:** lista de chats con agentes de IA y revisión de diffs, usando la **suscripción que el usuario ya paga** (Claude o Codex).

Su diferencia principal: **la IA ayuda a pensar, no a dejar de pensar.** Ante un bug, ZeusCode lleva al usuario al archivo, le muestra con un gráfico qué pasa en el código y le da 2 o 3 soluciones con sus pros y contras. **El usuario elige** según su proyecto o negocio. El estudiante escribe la solución con pistas; nadie pierde el conocimiento.

### La prueba de los 5 minutos
Un estudiante abre ZeusCode por primera vez, con un Arduino (clon) enchufado y **sin suscripción de IA**. En 5 minutos tiene que poder:
1. Escribir código y ver **errores y sugerencias en la línea**.
2. **Compilar y subir a la placa con un click.**
3. Lo mismo con JS y TS: errores por línea y ejecutar.

Todo sin instalar extensiones ni herramientas aparte.

## 2. Objetivos, no-objetivos y anti-objetivos

**Objetivos**
- Consumir poca RAM: menos de **300 MB** con un proyecto chico abierto y la IA apagada.
- Instalador **todo incluido**: Node LTS, Git for Windows (Git + Bash), `arduino-cli` con los cores AVR y RP2040, `clangd`, `typescript-language-server` y driver CH340.
- Lenguajes de fábrica: Arduino (C/C++), JavaScript, TypeScript, JSON y Markdown.
- Placas de fábrica: Arduino UNO, Nano (incluido el "Old Bootloader" de los clones) y Mega, y **Raspberry Pi Pico** (RP2040).
- Interfaz de IA estilo T3: lista de chats a la izquierda, un worktree por chat y vista grande de diffs.
- 3 modos de IA: 🎓 Pistas · 🧭 Guiado · ⚡ Directo.
- Perfil Worker: arquitecturas, plantillas, análisis de repos y tests listos.

**No-objetivos (por ahora)**
- macOS y Linux. Se agregan después de la etapa 1, porque GPUI ya los soporta.
- Raspberry Pi con Linux (despliegue remoto por SSH). Queda para después de la etapa 3.
- Un marketplace de extensiones.
- Edición colaborativa en tiempo real.
- Ofrecer IA propia o cobrar por ella.

**Anti-objetivos (aunque funcione técnicamente, sería un fracaso si…)**
- …el estudiante termina copiando código de la IA sin entenderlo. En modo Pistas, **la IA nunca escribe el código de la solución**.
- …el primer "subir a la placa" falla por un driver o un puerto. Ese es el momento de la verdad.
- …usa tanta RAM como VS Code.
- …usa la sesión de Claude o ChatGPT del usuario por fuera de las herramientas oficiales, violando sus términos.

## 3. Restricciones

- **Stack:** Rust + **GPUI** (el motor gráfico de Zed, licencia Apache-2.0) + **gpui-component** (Longbridge, Apache-2.0). Este último trae un editor con tree-sitter, LSP (diagnósticos, autocompletado, hover) y archivos de unas 200 mil líneas; el dato es de sus autores y **falta verificarlo en Windows**.
- **No es un fork de Zed.** Zed se usa como referencia de diseño. Si se copia código de Zed (GPL/AGPL), ese módulo y el proyecto pasan a GPL-3.0. Como el proyecto es abierto, se acepta, pero queda registrado.
- **Licencia de ZeusCode:** GPL-3.0. Es mi decisión: permite tomar código de Zed si hace falta y evita que alguien lo cierre.
- **La IA, solo por las herramientas oficiales.** ZeusCode es un cliente **ACP** (Agent Client Protocol, crate `agent-client-protocol`) que lanza los adaptadores oficiales: `@zed-industries/claude-agent-acp` para Claude Code y `@zed-industries/codex-acp` para Codex. El login y la suscripción los maneja cada herramienta; **ZeusCode nunca ve ni guarda tokens**.
- **Primera plataforma:** Windows 10 y 11 x64. GPUI en Windows usa DirectX 11.
- **Máquina de desarrollo:** 16 GB de RAM, 12 hilos y Rust por instalar. La primera compilación es lenta.
- **Nombre:** ya existe un "Zeus IDE" (Xidicone) y un "Zeus for Windows". Hay riesgo de confusión de marca; hay que revisarlo antes de publicar.

## 4. Enfoques considerados

| Enfoque | A favor | En contra | Decisión |
|---|---|---|---|
| Distribución de Zed (Zed + instalador + configuración) | Usable en semanas | No permite la lista de chats ni la vista de diffs estilo T3; la interfaz es de Zed | Descartado |
| Fork de Zed | Base enorme ya hecha | Hay que mantenerlo al día con Zed, que cambia cada semana; GPL obligatoria; meterse en el código de Zed igual | Descartado por Juan |
| Propio con Tauri + React + CodeMirror | Stack conocido, rápido de hacer | Rinde menos con archivos enormes; depende de WebView | Descartado por Juan |
| **Propio en Rust con GPUI + gpui-component** | El más rápido y liviano; control total | Hay que aprender Rust; GPUI casi no tiene documentación; lleva más tiempo | **Elegido por Juan** |

Fork de VS Code: descartado de entrada por el consumo de RAM (500–800 MB o más).

## 5. Decisiones de Juan (tal cual las tomó)

1. Editor **propio**, no fork. Zed solo como referencia.
2. Rust + GPUI, porque es "una cagada" que no sirva con archivos gigantes.
3. Interfaz T3 integrada: **lista de chats a la izquierda y vista de diffs**, más terminal, control de versiones y chat, todo en una ventana.
4. Para el estudiante, la IA **solo da pistas** y el estudiante escribe.
5. Para el worker, el flujo es **configurable**.
6. Para el worker: sugerencia de **arquitecturas** (desde cero o sobre repos clonados), **plantillas simples** (e-commerce y similares), **buenas prácticas** y **tests unitarios y e2e listos**.
7. Hacer **todo** (las 3 etapas). Nombre: **ZeusCode**.
8. El modo Pistas **no se bloquea**: cada usuario cambia de modo cuando quiere. Es decisión libre de ellos; no hay bloqueo de profe.
9. Se instala **donde quieran**: PC propia o PC de escuela, con o sin permisos de administrador.
10. El driver CH340 **no va dentro del instalador**: se **descarga de Microsoft Update Catalog** en el momento (fuente firmada).
11. **Instalador con checkboxes** para elegir componentes (Node, Git+Bash, Arduino, Pico, LSP, CH340).
12. **Monitor de consumo** (CPU y RAM) de lo que ZeusCode levanta, sobre todo los servidores locales.
13. **Vercel** desde ZeusCode: deploys y variables de entorno (subir y bajar).
14. **Asistente de PR**: armar el mensaje y elegir contra qué rama. Todo visual y fácil, sobre la terminal, estilo T3.
15. Sumar a Worker: **panel de puertos**, **Supabase**, **cliente de API**, **Linear** y **logs de Vercel en vivo**.

### 5.1 Decisiones del diseñador (para que Juan las revise)

- **Si falla el Spike 0** (gpui-component no aguanta Windows o 200 mil líneas): el plan B es usar el crate `editor` de Zed (la GPL ya está aceptada). Si eso también falla, se construye un editor propio sobre GPUI. Es un punto de decisión explícito del plan.
- **RAM:** los 300 MB son solo del proceso ZeusCode. Los servidores de lenguaje arrancan al abrir un archivo de su lenguaje y se cierran tras 10 minutos sin uso. Objetivo total (ZeusCode + hijos) con un sketch abierto: menos de 600 MB.
- **Carpeta sin Git y chats:** al crear el primer chat en una carpeta sin Git, ZeusCode ofrece "Activar historial" (`git init` + commit inicial) con un click, explicando para qué sirve. Sin eso, el chat funciona sin worktree, solo en modo Pistas o Guiado sobre la carpeta.
- **Aceptar cambios:** se aplican al working tree del usuario **sin commit**. Si el usuario tiene ediciones sin guardar en el mismo archivo o hay conflicto, se muestra en la vista de diffs para resolver a mano.
- **Modo Pistas, cumplimiento:** además de las instrucciones al agente, ZeusCode **rechaza los permisos de escritura de archivos y de terminal** del agente. Que la IA escriba la solución en el chat no se puede impedir al 100%: queda como "mejor esfuerzo" con instrucciones fuertes.
- **Valores en las anotaciones de bugs (etapa 2):** son explicados por la IA a partir del código (análisis estático). Los valores reales en vivo (instrumentar el sketch y leer el puerto serie) quedan para después de la etapa 3.
- **Idioma:** interfaz en español desde el día uno, con i18n preparado (es/en) desde el primer string.
- **Instalación:**
  - **Por usuario por defecto** (`%LOCALAPPDATA%\ZeusCode`, sin admin), con todo el toolchain dentro de esa carpeta.
  - **Driver CH340:** si hay permisos de admin, se descarga de Microsoft Update Catalog, se verifica la firma y se instala con `pnputil` (por H-56). Si no hay permisos, ZeusCode detecta la placa sin driver (`VID_1A86 PID_7523` en error) y muestra un aviso claro con un botón "Instalar driver (pide admin)" y la explicación para el técnico.

## 6. Diseño

### 6.1 Ventana principal (una sola)

```
┌──────────────┬──────────────────────────────┬──────────────────┐
│ 💬 Chats      │  sketch.ino   app.ts          │  Asistente       │
│ + Nuevo chat  │  12│ int d = sensor.read();   │  (modo 🎓 Pistas) │
│ ● Bug servo   │  13│ if (d < 10) ...  ⚠       │                  │
│ ○ Landing     │    │  ╰ d=0 si no responde    │  💡 3 opciones…  │
│──────────────│                               │                  │
│ 📁 Archivos   ├───────────────────────────────┤                  │
│ 🌿 Git (2)    │ $ bash   │ Monitor serie      │                  │
└──────────────┴──────────────────────────────┴──────────────────┘
 [▶ Compilar y subir]  Placa: Nano (Old Bootloader) · COM6   Modo: 🎓
```

- **Izquierda:** pestañas Chats, Archivos y Git.
- **Centro:** editor con pestañas; abajo, la terminal y el monitor serie.
- **Derecha:** el asistente, cuando hay un chat activo.
- **Barra inferior:** botón ▶, placa, puerto y modo de IA.

### 6.2 Módulos (crates del workspace)

| Crate | Responsabilidad |
|---|---|
| `zeus-app` | Binario, ventana, layout, comandos y atajos |
| `zeus-editor` | Envoltorio sobre el editor de gpui-component: pestañas, guardado, anotaciones en línea (inlays y bloques bajo la línea) |
| `zeus-lsp` | Lanza y gestiona servidores LSP por lenguaje (`clangd`, `typescript-language-server`) |
| `zeus-terminal` | PTY (`portable-pty` + ConPTY) y vista de terminal con Bash de Git for Windows por defecto |
| `zeus-git` | Estado, stage, commit, push, pull e historial, con el binario `git` incluido; worktrees para los chats |
| `zeus-board` | `arduino-cli` (CLI o daemon gRPC): detección de placas y puertos, compilación, subida y monitor serie; genera `compile_commands.json` para `clangd` |
| `zeus-agent` | Cliente ACP: sesiones, permisos, cambios propuestos y diffs |
| `zeus-tutor` | Lógica de los 3 modos, flujo de bug, opciones A/B/C y gráficos |
| `zeus-worker` | Arquitecturas, plantillas, análisis de repos y scaffolding de tests |
| `zeus-installer` | Instalador de Windows (MSI con WiX o Inno Setup: decide el builder) que incluye el toolchain |

### 6.3 Etapa 1 — Editor Maker (sin IA)

- Abrir carpetas y archivos, con pestañas, búsqueda en archivo y en proyecto, y paleta de comandos.
- Errores y sugerencias en la línea, autocompletado y hover para Arduino (por `clangd` + `compile_commands.json` de `arduino-cli`), JS y TS.
- **▶ Compilar y subir** con un click:
  - Detecta la placa y el puerto solo.
  - Si es un clon CH340 y falla la subida con el bootloader nuevo, **reintenta con "Old Bootloader"** y lo recuerda.
  - Los errores de compilación se convierten en marcas en la línea.
- Monitor serie con selector de baudios.
- ▶ para JS y TS: corre `node` o `npx tsx` sobre el archivo, o el script `dev` del `package.json`.
- Terminal Bash integrada.
- Panel de Git: cambios, diff por archivo, commit, push, pull e historial simple.
- Instalador todo incluido y por usuario. El driver CH340 se descarga de Microsoft Update Catalog solo si hay admin (ver 5.1).
  - **Instalador con checkboxes:** todo tildado por defecto (cumple la prueba de los 5 minutos). Si Node o Git ya están instalados, se detectan y se usan los del usuario. Muestra el espacio necesario.
- Proyectos de ejemplo: Blink, sensor ultrasónico + servo, y "hola mundo" en TS.

- **Monitor de consumo:** en la barra inferior, `⚡ CPU % · RAM MB` del total de ZeusCode y de sus procesos hijos. Al tocarlo se abre un panel con cada proceso (editor, dev servers como `npm run dev` con su puerto, servidores LSP, monitor serie): CPU, RAM, estado y botón **Detener**. Muestra un aviso si un proceso pasa el 80% de CPU por más de 30 s. Solo muestra procesos lanzados por ZeusCode (decisión del diseñador: los ajenos se ven en el Administrador de tareas).
- **Componentes:** *Configuración → Componentes* permite agregar después lo que se destildó en el instalador.

**Hecho cuando:** pasa la prueba de los 5 minutos en una PC Windows limpia con un Nano clon y con una Pico, y usa menos de 300 MB de RAM.

### 6.4 Etapa 2 — IA que enseña

- **Chats estilo T3:**
  - Lista a la izquierda.
  - Cada chat elige agente (Claude Code o Codex por ACP) y trabaja en su propio **git worktree**, para que varios chats no se pisen.
  - Estado visible en la lista: pensando, esperando, listo.
- **Vista de diffs grande:** por archivo y por bloque, con aceptar o rechazar cada uno. Al aceptar se hace merge del worktree a la rama del usuario.
- **Los 3 modos:**
  - 🎓 **Pistas:** el agente recibe instrucciones de sistema para **no escribir la solución**. ZeusCode además **bloquea** la escritura de archivos del agente: los permisos de ACP se rechazan solos en este modo. El agente explica, pregunta y da pistas graduadas (pista 1 → 2 → 3).
  - 🧭 **Guiado:** el agente propone 2 o 3 opciones; el usuario elige y el agente escribe la elegida; se revisa como diff.
  - ⚡ **Directo:** como T3. El agente hace todo y el usuario revisa el diff.
- **Flujo de bug** (en todos los modos):
  1. Detección: un error de compilación, un diagnóstico o el pedido del usuario.
  2. Lleva al archivo y a la línea.
  3. Anotación visual en el código: valores, flujo o "por qué falla", con un bloque bajo la línea y un mini diagrama de flujo opcional ("ver flujo ▸").
  4. Muestra 2 o 3 opciones con pros y contras para su caso.
  5. El usuario elige o pide que le expliquen más.
  6. Se escribe según el modo.
- **Configuración del flujo (worker):** modo por defecto, si siempre pide opciones o no, cuántas opciones, y si exige que pasen los tests antes de aceptar.
- **Sin suscripción:** el panel explica cómo conectar Claude Code o Codex. El resto del editor funciona igual.

### 6.5 Etapa 3 — Worker

- **Arquitecturas:**
  - **Desde cero:** un asistente pregunta qué app es, para cuántos usuarios y con qué datos. Propone 2 o 3 arquitecturas con un diagrama y pros y contras, el usuario elige y se genera el esqueleto.
  - **Sobre un repo clonado:** analiza la estructura, las dependencias y los puntos débiles, y propone mejoras ordenadas por impacto. El usuario elige cuáles aplicar.
- **Plantillas simples:** e-commerce, landing, CRUD con login y API REST. Son **repos plantilla mantenidos por el proyecto** y su stack exacto lo decide el builder (sugerencia: Next + Supabase, el stack que Juan domina).
- **Buenas prácticas:** formateo y linter configurados al crear un proyecto, y un checklist visible.
- **Tests listos:** Vitest y Playwright preconfigurados. Comando "crear test para esta función o pantalla", que en modo Pistas genera el esqueleto y las pistas, no el test completo.
- **Vercel** (sobre la CLI oficial `vercel`; el login lo hace la CLI y ZeusCode nunca guarda tokens):
  - Vincular el proyecto, ver los deploys con su estado y hacer deploy de preview o de producción (producción pide confirmación).
  - **Variables de entorno:** tabla por entorno (Development, Preview, Production) con los valores **ocultos por defecto**; bajar a `.env.local` (`vercel env pull`), subir una o varias desde el `.env` (`vercel env add`) y ver las diferencias entre el `.env` local y Vercel. Nunca se escriben valores en logs, historial de chats ni commits (H-10); `.env*` se agrega al `.gitignore` si falta.
- **Asistente de PR** (sobre `git` y la CLI oficial `gh`):
  - Elegir la rama destino de una lista (con `main`/`develop` sugeridas), ver los commits y el diff que entran.
  - Mensaje del PR generado a partir del diff y los commits (título + qué cambia + cómo probarlo), editable antes de crear. En modo Pistas, la IA propone la estructura y el usuario escribe.
  - Crear el PR (borrador o listo), con el link al terminar.
- **Panel de puertos:** qué proceso escucha en cada puerto local (:3000, :5432…), si lo lanzó ZeusCode o no, y botón **Liberar puerto** (pide confirmación si el proceso no es de ZeusCode).
- **Supabase** (sobre la CLI oficial `supabase`; login por la CLI):
  - Ver tablas, columnas y políticas RLS del proyecto vinculado.
  - Migraciones: listar, crear y **probar primero en una base local** (Postgres local o PGlite) antes de aplicarlas; aplicar a remoto pide confirmación y muestra el SQL (H-05). Recordatorio de `GRANT` en tablas nuevas (H-02).
  - La service role key nunca se muestra entera ni se guarda en archivos versionados (H-10).
- **Cliente de API:** pedidos HTTP (método, URL, headers, body) con colecciones guardadas en `.zeuscode/requests/*.http` (formato de texto versionable); variables tomadas del `.env` sin mostrar secretos; respuesta con formato y tiempos.
- **Linear** (API oficial con token personal guardado en el almacén de credenciales de Windows, nunca en archivos): ver mis issues, cambiar estado, y **crear la rama desde un issue** con el nombre sugerido por Linear; el asistente de PR enlaza el issue.
- **Logs de Vercel en vivo:** al fallar un deploy, mostrar el log de build y los errores de runtime (`vercel logs`), con el archivo y la línea clickeables cuando el log los trae.

- **Visual sobre la terminal:** cada acción muestra el comando real que corre (`vercel env pull…`, `gh pr create…`) en un bloque desplegable, para aprender qué hace por debajo.


### 6.6 Pedidos nuevos (sin diseñar todavía)

- **`console.log` en línea (pedido de Juan, 2026-12-14).** Al correr un `.js` con ▶, lo que imprime cada `console.log` / `console.error` aparece al lado de la línea que lo llamó, como un depurador (estilo Quokka). Idea a validar: correr node con un `--require` propio que envuelve `console.*`, toma la línea de la pila (`new Error().stack`) y manda `{archivo, línea, texto}` por un canal aparte; el editor lo dibuja como texto tenue al final de la línea y en rojo para `console.error`. Tiene que andar **tanto en server components como en client components** (Next/React): el lado servidor sale del proceso node (el `--require` de arriba, también con `next dev`); el lado cliente sale del navegador, así que hace falta otra vía (idea: conectarse al navegador por Chrome DevTools Protocol y escuchar `Runtime.consoleAPICalled`, que ya trae archivo y línea con source maps; o un script inyectado en dev que mande los logs a ZeusCode por WebSocket). Abierto: ¿se actualiza solo al guardar, o en vivo? ¿también para el monitor serie de Arduino (`Serial.println`)?

- **Crear un proyecto nuevo desde ZeusCode (pedido de Juan, 2026-12-14).** Un comando "Nuevo proyecto" con Next.js o React (Vite) que hace todas las preguntas dentro de ZeusCode (nombre, carpeta, TypeScript sí/no, Tailwind, App Router, etc.) y después corre el generador sin preguntas (`create-next-app <nombre> --ts --tailwind --app --eslint --use-npm --yes` / `npm create vite@latest <nombre> -- --template react-ts`), muestra el avance en el panel de salida y abre la carpeta al terminar. Encaja con las plantillas de Arduino/Pico que ya prevé la Etapa 1.

- **Zoom en el código y en el Mapa (pedido de Juan, 2026-12-15).** Ctrl + rueda, Ctrl + `+` / `-` y Ctrl+0 para volver: en el editor agranda la letra (se guarda en la configuración, `font_size`); en el Mapa escala el diagrama alrededor del mouse.
- **El Mapa no pierde lo que abriste (pedido de Juan, 2026-12-15).** Al volver a Archivos, el archivo que estabas viendo en el Mapa queda abierto en una pestaña del editor, y al volver al Mapa siguen las mismas carpetas abiertas, el archivo elegido y la posición (hoy se recarga desde cero).
- **Ramas en el panel de Git (pedido de Juan, 2026-12-15).** Ver la rama actual, cambiar de rama, crear una nueva (y desde un issue de Linear, ver la etapa 3). Junto con el **Asistente de PR** (§6.5).

## 7. Riesgos

| Riesgo | Impacto | Mitigación |
|---|---|---|
| gpui-component inmaduro en Windows o con archivos grandes | Alto: es la base de todo | **Spike 0**: compilar su ejemplo `editor` en Windows y abrir un archivo de 200 mil líneas antes de nada |
| GPUI sin API estable (cambia con Zed) | Medio | Fijar las versiones (git rev) y actualizar a propósito |
| Curva de Rust | Medio | Claude escribe la mayor parte; módulos chicos y con tests |
| PCs viejas sin DirectX 11 | Medio | Probar en una PC de estudiante real en la etapa 1 |
| Términos de Anthropic y OpenAI | Alto | Solo los adaptadores oficiales por ACP; nunca tocar tokens |
| Nombre ZeusCode vs "Zeus IDE" | Bajo o medio | Revisión de marca antes del lanzamiento público |
| Alcance (3 productos) | Alto | Etapas cerradas; cada etapa se entrega usable antes de abrir la siguiente |

## 8. Lo que queda para el builder

- Instalador por usuario: MSI (WiX) o Inno Setup, y si las herramientas pesadas se descargan en la instalación o vienen dentro (excepto el CH340, que siempre se descarga).
- `arduino-cli` por CLI o por daemon gRPC.
- Estructura exacta de los crates, manejo de estado y formato de configuración (sugerido: TOML en `%APPDATA%\ZeusCode`).
- Tema visual (claro y oscuro) e íconos.
- Stack de las plantillas de la etapa 3.
- Formato de los mini diagramas (dibujado en GPUI o generado como Mermaid y renderizado).

- **Dónde va la arquitectura / scaffolding (pedido de Juan, 2026-12-14).** (1) Mientras se elige, el asistente de arquitectura ocupa el **centro**: muestra el diagrama de la opción y un **árbol de vista previa** de las carpetas y archivos que va a crear, con casillas para sacar lo que no se quiera ("lo que va a pasar" antes de que pase). (2) Una pestaña **Mapa** a la izquierda (junto a Chats, Archivos y Git) que muestra los módulos del proyecto (front, API, base de datos) en lugar de los archivos; sirve sobre todo para entender un repo clonado. (3) Al **minimizar** el asistente, queda como pestaña a la izquierda, como las demás. Al generar, los archivos nuevos aparecen en Archivos.
- **Barra de abajo según el proyecto (pedido de Juan, 2026-12-14).** Los botones de placa (Compilar y subir, puerto, Monitor serie, baudios) solo en proyectos Arduino/Pico; en JS/TS ▶ Ejecutar con los scripts del `package.json`, Detener y el link `localhost:PUERTO`; en otras carpetas, nada de eso. Un proyecto nuevo elige su barra solo por su tipo. Se hace en el Plan 2C (Task 7).
- **Login y vincular un repo sin ir a Google (pedido de Juan, 2026-12-14).** En el panel de Git, cuando falta algo, ZeusCode muestra los pasos con los **comandos reales** y un botón **Correr en la terminal** (y **Copiar**) para cada uno, en vez de solo un mensaje de error: (1) carpeta sin Git → `git init` y primer commit; (2) sin nombre o email → `git config --global user.name "…"` y `user.email`; (3) sin login → `gh auth login` (o la ventana del Git Credential Manager al hacer push); (4) sin remoto → crear el repo en GitHub (`gh repo create`, o pegar la URL de uno existente) y `git remote add origin <URL>`; (5) primer envío → `git push -u origin <rama>`. Se dispara desde los errores que ya detecta el 2C (`NoUpstream`, `AuthFailed`, sin identidad) y también desde un botón **Ayuda: conectar con GitHub**. ZeusCode nunca ve ni guarda tokens: el login lo hacen `gh` o el Credential Manager.
- **Mapa que se puede reorganizar (pedido de Juan, 2026-12-14).** En la pestaña Mapa, las carpetas se ven como un árbol con ramas e hijos y se pueden **arrastrar para moverlas**. Al soltar, ZeusCode mueve los archivos y **actualiza los imports solo**: para JS/TS le pide los cambios a `typescript-language-server` con `workspace/willRenameFiles` (lo mismo que usa VS Code) y los aplica antes de mover; muestra la lista de archivos que va a tocar y se puede deshacer. Para Arduino (`#include "..."`) se actualizan las rutas relativas con una búsqueda simple.
