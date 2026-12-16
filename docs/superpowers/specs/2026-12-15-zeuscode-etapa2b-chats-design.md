# ZeusCode — Etapa 2-B: varios chats, lista "💬 Chats" e historial

Fecha: 2026-12-15 · Pedido de Juan: "el historial de chats también" y "continuá con la 2-B". Sale de los no-objetivos de la 2-A (`2026-12-14-zeuscode-etapa2a-chat-design.md` §2) y del diseño general §6.1 y §6.4.
Rama del plan: `plan-2b-chats` (desde `main` 4605fe5). En paralelo, sobre `main`, se hace el plan chico (zoom, Mapa que no pierde lo abierto, ramas en Git): los puntos de contacto se nombran en §5.6.

## 1. Intención

Hoy el Asistente tiene **un solo chat** que vive en memoria: si cerrás ZeusCode, se pierde, y no podés tener dos conversaciones a la vez. La 2-B hace lo que T3 y la página prometen: **una lista de chats a la izquierda**, cada uno con su estado, que **sigue ahí al volver a abrir ZeusCode** y que se puede retomar donde quedó.

## 2. Objetivos, no-objetivos y anti-objetivos

**Objetivos:**
1. **Varios chats por proyecto.** "+ Nuevo chat" crea uno; cada chat es una sesión de Claude Code distinta.
2. **Lista "💬 Chats" en el panel izquierdo**, como en la página: punto de estado, título y a la derecha el agente o el estado ("Claude", "listo").
3. **Historial entre sesiones.** Al abrir el proyecto otra vez, la lista está; al tocar un chat se ve la conversación completa y se puede seguir.
4. **Trabajar en paralelo.** Un chat puede estar pensando mientras mirás otro; el punto avisa cuando uno **te necesita** (un permiso) o **terminó**.
5. **Vista grande de un diff.** Desde la tarjeta de permiso, "Ver en grande" abre el cambio en el centro, con navegación por bloques.
6. **Codex preparado, no activado.** La arquitectura admite otro agente ACP; la opción aparece solo si está instalado (en la PC de Juan no lo está).

**No-objetivos (van después):**
- **Un git worktree por chat** y **aceptar o rechazar bloque por bloque** → plan propio (2-B.2), ver §7 D3.
- Modos Pistas, Guiado y Directo → 2-C.
- Buscar dentro del texto de los chats, exportarlos, compartirlos.
- Sincronizar chats entre PCs.

**Anti-objetivos (aunque funcione, sería un fracaso):**
- Que ZeusCode **lea, copie o guarde** las conversaciones de Claude Code desde `~/.claude` o guarde tokens o claves (H-10). El historial lo trae el propio agente por ACP.
- Que tener 5 chats deje la PC sin RAM: los chats quietos no tienen proceso.
- Que un permiso de un chat que no estás mirando quede escondido y la conversación se trabe sin que lo sepas.
- Que se pierda el texto que estabas escribiendo al cambiar de chat.

## 3. Lo que confirmé antes de diseñar

- **El adaptador `@zed-industries/claude-agent-acp` 0.23.1 (el que ZeusCode fija) soporta retomar.** En `dist/acp-agent.js`: `agentCapabilities.loadSession: true` y `sessionCapabilities: { fork, list, resume, close }`. `session/load` **vuelve a mandar todo el historial** como `session/update` (mensajes del usuario, respuestas, herramientas) y después los comandos `/`. Lo lee de los archivos de Claude Code con el SDK oficial (`getSessionMessages`): ZeusCode no toca esos archivos.
- **El crate Rust `agent-client-protocol` 5.9** (schema 1.25) trae `LoadSessionRequest` **sin** feature inestable. `resume`, `fork` y `list` están detrás de features `unstable_*`: no los usamos.
- En el replay llegan **`user_message_chunk`**, que hoy `map_update` descarta: hay que mapearlos.
- Un mismo proceso del adaptador puede tener varias sesiones, pero el cliente de ZeusCode hoy es **un proceso = una sesión** (`client::handshake`).

## 4. Enfoques considerados

| Enfoque | Pros | Contras | Decisión |
|---|---|---|---|
| **A. Un proceso por chat activo; los quietos sin proceso y se retoman con `session/load`** | Reusa todo el cliente de la 2-A (un hilo, una sesión); un chat que se cuelga no tira los demás; la RAM se controla cerrando los quietos | Abrir un chat quieto tarda lo que tarda arrancar el adaptador (~2–4 s) | **Elegido** |
| B. Un solo proceso con muchas sesiones | Un solo `node` + `claude`; cambiar de chat es instantáneo | Hay que multiplexar comandos, eventos y permisos por sesión en el cliente; un cuelgue tira todos los chats | Descartado por ahora; se puede migrar sin cambiar la UI |
| C. Guardar el texto de cada chat en disco y mostrarlo sin el agente | Ver chats viejos sin red ni Claude | Duplica conversaciones (y posibles secretos pegados) fuera de Claude Code; hay que mantener un formato propio | Descartado (ver D2); el agente es la fuente de verdad |

## 5. Diseño

### 5.1 Cómo se ve (sale de la página, `.mock` → `💬 Chats` y la tarjeta "Chats con agentes, estilo T3"; H-80)

- **Panel izquierdo:** una pestaña más, primera: **💬 Chats · 📁 Archivos · 🔎 Buscar · 🌿 Git**, con el mismo estilo de pestaña subrayada de amarillo (`underline_tab`). Debajo, el título de sección "💬 CHATS" y a la derecha un botón chico **＋ Nuevo**.
- **Fila de chat** (`.it` de la página): padding 6×9, radio 7, texto `--muted`; el chat abierto con el estilo activo (tinte amarillo y barrita izquierda). Contenido: **punto** de 7 px, **título** cortado con "…", y a la derecha en `--dim` 11 px el agente ("Claude") o el estado ("listo", "te necesita").
- **Colores del punto:**
  - amarillo **titilando**: pensando (`Busy`);
  - naranja: **te necesita** (hay un permiso esperando);
  - verde: **terminó** y no lo miraste todavía;
  - `--dim`: quieto;
  - rojo: se cortó (agente caído o error).
- **Menú con clic derecho** en la fila: Renombrar, Borrar (pide confirmación). Borrar quita el chat de la lista de ZeusCode; la sesión de Claude Code no se toca *(decisión mía)*.
- **Header del Asistente:** el título del chat en vez de "Claude Code" solo; el agente queda como texto chico.
- **Vista grande de diff:** botón "Ver en grande" en la tarjeta de permiso → el centro muestra el diff con el estilo de diff de la página (columna de número, fondos verde/rojo al 7 %, tachado), con "↑ bloque anterior / ↓ siguiente", y los mismos Aceptar / Rechazar a lo ancho. Esc vuelve al editor.

### 5.2 Ciclo de vida de un chat

1. **+ Nuevo chat** → fila nueva "Chat nuevo" (punto `--dim`), panel del Asistente abierto con el foco en la caja. El proceso arranca recién **al mandar el primer mensaje** *(decisión mía: no gastar RAM en chats vacíos)*.
2. **Primer mensaje** → `session/new`; ZeusCode guarda el `sessionId` en el índice y pone como título las primeras ~40 letras del mensaje *(decisión mía)*. Se puede renombrar.
3. **Cambiar de chat** → el panel muestra el otro; el que estaba trabajando **sigue** en segundo plano. El texto sin mandar de la caja se guarda por chat (en memoria).
4. **Chat quieto**: sin turno ni permiso abierto durante **10 minutos** → su proceso se cierra *(decisión mía)*. La conversación queda en el panel mientras ZeusCode esté abierto.
5. **Abrir un chat sin proceso** (otro día, o cerrado por quieto) → arranca el adaptador con `session/load {sessionId, cwd}`; el panel muestra "Cargando la conversación…" y se llena con el replay. Recién después se puede escribir.
6. **Límite:** como mucho **3 chats con proceso** a la vez *(decisión mía)*. Para abrir un cuarto se cierra el quieto más viejo; si los tres están trabajando o esperando un permiso, el panel lo dice y no arranca otro.

### 5.3 Qué se guarda y dónde

- Archivo por proyecto: `%APPDATA%\ZeusCode\chats\<hash>.json`, donde `<hash>` es un hash estable de la ruta real de la carpeta (minúsculas, `\`). JSON *(decisión mía: es una lista de registros; TOML no ayuda)*.
- Contenido: `{ "version": 1, "project": "<ruta>", "last_open": "<id>", "chats": [ { "id", "session_id", "agent": "claude", "title", "created", "updated" } ] }`.
- **Nunca** el texto de la conversación, adjuntos, salidas de herramientas ni nada que pueda tener secretos (H-10). El texto lo trae `session/load`.
- Escritura atómica (archivo temporal + renombrar). Archivo roto → se renombra a `.bak` y se empieza vacío; ZeusCode nunca se cae por esto.

### 5.4 Por dentro

- **`zeus-agent`:**
  - `AgentHandle::start` recibe cómo abrir la sesión: `SessionStart::New` o `SessionStart::Load(session_id)`.
  - Evento nuevo `AgentEvent::SessionStarted(String)` con el id (para guardarlo) y `AgentEvent::UserText(String)` para los `user_message_chunk` del replay.
  - `session/load` que falla (la sesión ya no existe en Claude Code) → `AgentEvent::LoadFailed(String)`; el proceso se cierra.
  - `Ready` llega **después** del replay (el adaptador responde a `session/load` cuando terminó de mandar el historial).
- **`model/chats.rs` (nuevo, puro):** el índice (cargar, guardar, crear, renombrar, borrar, tocar `updated`), el título desde el primer mensaje, y el hash del proyecto.
- **`model/chat.rs`:** modo replay (`begin_replay` / `end_replay`): durante el replay los `ToolCall` completados **no** disparan recarga de pestañas ni la marca "permitido por tu configuración", y `UserText` arma burbujas del usuario. Estado para el punto: `ChatDot` calculado del `Phase`, de los permisos esperando y de "no visto".
- **`model/sessions.rs` (nuevo, puro):** qué chats tienen proceso, cuál cerrar por quieto (10 min) y cuál desalojar por el límite de 3.
- **`Workspace`:** en vez de un `agent` suelto, un mapa `chat_id → LiveChat { handle, rx, gen, replies }`. Un solo bucle de drenado recorre todos los chats vivos; los eventos se aplican al `Chat` de cada uno (los chats viven en el workspace, el panel muestra el activo).
- **Codex:** `AgentKind { Claude, Codex }` en el índice y en el arranque. `find_codex_acp()` devuelve `None` en esta PC → la opción no se muestra. No se instala nada.

### 5.5 Errores y casos borde

- **Permiso en un chat que no estás mirando:** punto naranja, y una notificación "«<título>» te necesita" con botón Ver. El turno espera; nunca se acepta solo.
- **`session/load` falla:** el chat queda con punto rojo y el aviso "Esta conversación ya no está en Claude Code" con **Empezar de nuevo con este título** y **Borrar**.
- **Cambiar de carpeta:** se cierran todos los procesos (como hoy) y se carga la lista del otro proyecto.
- **Cerrar ZeusCode con chats trabajando:** se avisa ("2 chats están trabajando: se van a cortar") y se cortan con `shutdown`; la conversación hasta ahí queda en Claude Code.
- **Dos chats editan el mismo archivo:** sin worktrees no se puede aislar. Cada edición sigue pidiendo permiso; la tarjeta agrega "Otro chat también cambió este archivo" si otro chat lo editó en esta sesión *(decisión mía, mitigación hasta la 2-B.2)*.
- **`Claude Code` desactualizado o sin sesión:** los mismos estados de la 2-A.1, por chat.

### 5.6 Qué se toca que también cambia en paralelo (plan chico en `main`)

- `crates/zeus-app/src/ui/workspace.rs`: `enum LeftTab` (agregar `Chats`), los campos del agente en `struct Workspace` y `render` (vista grande de diff en el centro). El plan chico toca `toggle_map`, el zoom del editor y `settings`.
- `crates/zeus-app/src/ui/workspace/shell.rs`: `render_left` (pestaña y título de sección). El plan chico puede tocar la parte de Git del mismo panel (ramas).
- `crates/zeus-app/src/model/settings.rs`: la 2-B **no** lo toca (los chats van en su propio archivo).
- El plan de implementación empieza cada tarea con `git merge main` para tomar lo del plan chico.

## 6. Pruebas

- `zeus-fake-acp` gana escenarios `load` (responde a `session/load` mandando un historial: usuario, respuesta, una herramienta completada) y `load_missing` (error).
- Tests puros del índice (ida y vuelta JSON, archivo roto, hash estable con mayúsculas y barras), del replay en `Chat`, del punto de estado y de la política de procesos.
- Una corrida con el adaptador real: crear chat, mandar "decí ok", cerrar el proceso, `session/load`, ver que el historial vuelve.
- Capturas con `script\shot.ps1` (sin `-Keys` salvo aviso, H-84).

## 7. Decisiones mías (para que Juan las revise)

- **D1. Un proceso por chat activo, máximo 3, los quietos se cierran a los 10 min** (enfoque A). Cuida la RAM, como la pausa de los errores en vivo.
- **D2. No guardo el texto de las conversaciones:** solo un índice. El historial lo devuelve Claude Code con `session/load`. Ventaja: no quedan copias de lo que pegaste (claves, datos). Desventaja: sin Claude Code no se puede ver un chat viejo.
- **D3. Worktree por chat y aceptar por bloque, en un plan aparte (2-B.2).** Por qué: cada worktree necesita su propio `node_modules` (o un link), su servidor de desarrollo en otro puerto y un paso de "unir a tu rama" con conflictos; además aceptar por bloque necesita que el agente escriba en una copia (el worktree) y no en tus archivos. Es un cambio grande y riesgoso: primero que la lista y el historial funcionen.
- **D4. El chat nuevo no arranca el agente hasta el primer mensaje.**
- **D5. Título = primeras ~40 letras del primer mensaje**, renombrable.
- **D6. Borrar un chat lo saca de ZeusCode, no de Claude Code.**
- **D7. Chats es la primera pestaña del panel izquierdo**, como en la página.

## 8. Riesgos

| Riesgo | Impacto | Mitigación |
|---|---|---|
| El replay de `session/load` cambia de forma en otra versión del adaptador | Medio | El adaptador está fijado (`ADAPTER_PACKAGE`); test con el adaptador real antes de subir la versión |
| Replays largos traban la UI | Medio | Se drena por lotes como hoy (33 ms) y se pinta una vez por lote |
| 3 procesos de Claude Code usan mucha RAM | Medio | Límite + cierre de quietos; el panel ⚡ ya los muestra y permite Detener |
| Dos chats pisan el mismo archivo | Medio | Permiso siempre + aviso en la tarjeta; aislamiento real en 2-B.2 |
| Choques con el plan chico en `workspace.rs` | Bajo | Puntos de contacto nombrados (§5.6) y `git merge main` al empezar cada tarea |

## 9. Preguntas para Juan

1. ¿Worktree por chat en un plan aparte (2-B.2), como propongo, o lo querés ya en la 2-B?
2. ¿Está bien no guardar el texto de los chats (solo el índice), aunque así no se puedan ver sin Claude Code?
3. ¿Máximo 3 chats trabajando a la vez y cierre de los quietos a los 10 minutos?
4. Mientras no haya worktrees: ¿alcanza con la vista grande + aceptar el cambio entero?
