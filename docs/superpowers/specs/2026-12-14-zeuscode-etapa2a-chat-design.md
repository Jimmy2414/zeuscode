# ZeusCode — Etapa 2, parte A: el asistente de IA (un chat con Claude Code por ACP) — diseño

Fecha: 2026-12-14 · Pedido de Juan: "vamos por la etapa 2… mandale nomás directo al diseño del 2A". Rama `etapa2a`, creada desde `fix-map-scroll` (que sale de `main` ff5df21).
Diseño general: `docs/superpowers/specs/2026-12-14-zeuscode-design.md` §6.4. Referencia visual: la página de Juan, `~\zeuscode-web\index.html`: el panel `.assist` del mockup de arriba y la lista "💬 Chats" de `.side` (H-80: el diseño sale de su mockup).

## 1. Intención

La Etapa 2 es "IA que enseña". Antes de los modos (Pistas, Guiado, Directo) y del flujo de bug, hace falta la base: **ZeusCode conversa con Claude Code usando la suscripción que Juan ya paga**, sin ver nunca sus tokens, y **ningún archivo cambia sin que el usuario vea el diff y diga que sí**.

La 2-A es esa base, chica y probada de punta a punta. Así la 2-B (varios chats y worktrees), la 2-C (los modos) y la 2-D (el flujo de bug) se construyen sobre algo que ya anda.

## 2. Objetivos, no-objetivos y anti-objetivos

**Objetivos (la 2-A está hecha cuando):**
1. Desde ZeusCode, con un proyecto abierto, le escribís a Claude Code y la respuesta llega **en vivo**, palabra por palabra, en el panel de la derecha.
2. Cuando Claude quiere leer, buscar o correr algo, se ve **qué hace y el comando real**, como un bloque plegable.
3. Cuando Claude quiere **cambiar un archivo o correr un comando**, aparece una tarjeta con el diff (o el comando) y los botones **✓ Aceptar / Rechazar**. Los cambios de archivos (Edit/Write) **siempre** piden permiso: ZeusCode fija el modo "default" de Claude Code en cada sesión. Lo que se ejecuta sin preguntar porque la configuración de Claude del usuario ya lo permite (ver §5.3 y la decisión pendiente en §9) **igual se ve** en la conversación, marcado "permitido por tu configuración de Claude".
4. Si Claude Code no está instalado o no tiene sesión iniciada, el panel explica cómo arreglarlo en un paso, y el resto de ZeusCode funciona igual.
5. **Detener** corta la respuesta en curso.

**No-objetivos (van después):**
- Varios chats, la lista "💬 Chats" con estados y los git worktrees → 2-B.
- La vista grande de diffs por bloque → 2-B. En la 2-A el diff se ve en la tarjeta de permiso.
- Los modos Pistas, Guiado y Directo → 2-C. En la 2-A el comportamiento es el de "pedir permiso para todo".
- Flujo de bug con anotaciones en el código → 2-D.
- Codex: no está instalado en la PC de Juan. La arquitectura lo admite (mismo protocolo, otro adaptador), pero se agrega y se prueba en la 2-B.
- Guardar el chat entre sesiones: en la 2-A vive en memoria mientras ZeusCode está abierto.

**Anti-objetivos (aunque funcione, sería un fracaso):**
- Que ZeusCode lea, guarde o muestre tokens o claves. El login lo hace Claude Code.
- Que un archivo cambie **sin que el usuario se entere**: lo que no pasa por un "Aceptar" se ve marcado en la conversación, con su diff.
- Que la interfaz se trabe mientras el agente piensa o escribe.
- Que se cuele un adaptador no oficial o algo que toque la cuenta por fuera de Claude Code (términos de Anthropic).

## 3. Restricciones (del diseño general y del proyecto)

- Solo herramientas oficiales: ZeusCode es **cliente ACP** (crate `agent-client-protocol`, 5.9.0 en crates.io al 2026-12-14) y lanza el adaptador oficial **`@zed-industries/claude-agent-acp`** (0.23.1 en npm, binario `claude-agent-acp`). Claude Code 2.1.347 ya está instalado (`claude` en el PATH).
- Nada de trabajo pesado en el hilo de la interfaz: el proceso, el protocolo y las lecturas de archivos van en segundo plano.
- Todo texto visible pasa por `t`/`tf`, con claves en `locales/{es,en}.toml`.
- Los procesos que lanza ZeusCode entran al Job Object (`zeus_core::job::adopt`), así no quedan huérfanos.
- Se compila y se prueba solo con `script\build.cmd` / `script\test.cmd`.
- RAM: ZeusCode sigue por debajo de 300 MB. El adaptador y Claude Code son procesos aparte: se ven en el monitor de consumo como procesos hijos, con su botón **Detener**.

## 4. Enfoques considerados

- **A · Cliente ACP con el adaptador oficial** *(elegido; ya lo decidía el diseño general §3)*. Es lo que usa Zed y trae el protocolo completo: respuesta en vivo, herramientas, pedidos de permiso con el diff, y lectura y escritura de archivos a través del editor. La sesión y el login quedan en Claude Code.
- **B · Correr `claude -p --output-format stream-json` directo.** Es más simple de arrancar, pero no trae un protocolo de permisos: Claude escribiría los archivos solo, y eso rompe el anti-objetivo central. Tampoco sirve para Codex. Descartado.
- **C · Hablar con la API de Anthropic.** Pide una clave de API (no usa la suscripción) y ZeusCode tendría que guardarla. Descartado por el diseño general.

## 5. Diseño

### 5.1 Cómo se ve (sale del panel `.assist` de la página)

```
┌ Archivos │ editor (page.tsx)                    │ AI  Claude Code        ⏹ ✕ ┐
│          │ …                                     │ ─────────────────────────── │
│          │                                       │            [vos] arreglá el │
│          │                                       │                  total…     │
│          │                                       │ El total ignoraba qty…      │
│          │                                       │ ▸ Leyó app/page.tsx          │
│          │                                       │ ▸ $ npm test   (ver salida) │
│          │                                       │ ┌ Quiere editar page.tsx ─┐ │
│          │                                       │ │ − a + i.price           │ │
│          │                                       │ │ + a + i.price * i.qty, 0│ │
│          │                                       │ │ [✓ Aceptar] [Rechazar]  │ │
│          │                                       │ └─────────────────────────┘ │
│          │                                       │ ┌ Escribile a Claude…  ─┐   │
│          │                                       │ │ 📎 page.tsx           ⏎ │ │
└──────────┴───────────────────────────────────────┴─────────────────────────────┘
```

- **Panel "Asistente" a la derecha**, redimensionable, que se abre y se cierra con **Ctrl+L**, con **Ver → Asistente**, con la paleta y con un botón **✨ IA** en la barra de estado. Recuerda su ancho en `settings.toml`, igual que el panel de abajo.
- **Encabezado:** "AI" en un círculo, "Claude Code", el estado (pensando… / listo) y los botones **⏹ Detener** y **✕ Cerrar**. Cerrar oculta el panel pero no corta la conversación.
- **Burbujas:**
  - las del usuario, a la derecha, con fondo amarillo tenue (como `.msg.u` de la página);
  - las de Claude, a la izquierda, con el texto en vivo y los bloques de código en letra mono.
- **Herramientas:** una fila plegable por acción ("▸ Leyó `app/page.tsx`", "▸ Buscó `getCart`", "▸ `$ npm test`") con su estado (⏳ / ✓ / ✖). Al desplegarla se ve el comando o la salida que manda el agente ("visual sobre la terminal" del diseño general).
- **Tarjeta de permiso:**
  - Para un cambio de archivo, muestra el diff con las líneas en rojo y verde, como `.ln.del` / `.ln.add` de la página.
  - Para un comando, muestra el comando exacto.
  - Botones: **✓ Aceptar** y **Rechazar**. Rechazar es el botón por defecto (Esc), igual que "Cancelar" en el Mapa.
  - Si el agente ofrece "permitir siempre en este chat", se muestra como un tercer botón chico, nunca preseleccionado.
- **Caja de texto abajo:**
  - Enter envía y Shift+Enter hace un salto de línea.
  - Una ficha **📎 archivo activo** (se puede quitar con ✕) manda el archivo abierto como contexto. Si hay texto seleccionado, manda la selección con sus números de línea.

### 5.2 Conectar Claude Code (estados del panel antes del primer mensaje)

1. **Falta el adaptador** (no está `%LOCALAPPDATA%\ZeusCode\tools\acp\node_modules\.bin\claude-agent-acp.cmd`):
   - El panel muestra "Conectar Claude Code" y el comando que va a correr: `npm install --prefix "%LOCALAPPDATA%\ZeusCode\tools\acp" @zed-industries/claude-agent-acp@0.23.1`.
   - El botón lo corre en el panel de salida, como Nuevo proyecto, y al terminar sigue solo.
   - La versión queda fija: actualizarla es un cambio de código, así una versión nueva del adaptador no rompe a nadie sin aviso.
2. **Falta Node:** el mismo aviso y el link que ya usa Nuevo proyecto.
3. **Falta Claude Code o no tiene sesión.** El adaptador responde el error `auth_required` de ACP. ZeusCode anuncia la capacidad `terminal-auth` en `initialize`, así el adaptador le dice qué comando de login correr. ZeusCode nunca mira `~/.claude` ni ningún archivo de credenciales.
   - El panel dice "Iniciá sesión en Claude Code" con un botón **Abrir terminal**, que abre la terminal de ZeusCode con `claude` escrito (sin apretar Enter). Ahí el usuario hace `/login`.
   - Después, **Revisar de nuevo**.
   - ZeusCode nunca ve el login.
4. **Listo:** el chat.

### 5.3 Por dentro

- **Crate nuevo `zeus-agent`** (como ya preveía la tabla de módulos del diseño general). No conoce GPUI: es probable sin interfaz.
  - `AgentProcess`: lanza el adaptador con stdio por tuberías, con `cwd` en la raíz del proyecto y adoptado en el Job. Si el proceso muere, avisa.
  - El cliente ACP corre en su **propio hilo**, con un runtime chico solo para el protocolo, y se comunica con la interfaz por canales. La interfaz nunca espera al agente.
  - Ciclo: `initialize` (capacidades del cliente: **leer y escribir archivos sí, terminal no** en la 2-A) → `session/new` (cwd = raíz) → `session/prompt` por cada mensaje → `session/cancel` para Detener.
  - Eventos hacia la interfaz:
    - `Text(chunk)`;
    - `Thought(chunk)` (se muestra plegado como "pensando");
    - `ToolCall{id, title, kind, status, content}`;
    - `Permission{id, tool, options}`;
    - `TurnEnded(reason)`;
    - `NeedsLogin`;
    - `Died(msg)`.
- **Lo que verificamos en el código del adaptador 0.23.1** (`dist/acp-agent.js`, 2026-12-14):
  - Claude Code **lee y edita los archivos con sus propias herramientas, directo en el disco**. Las funciones `fs/*` del cliente solo se pasan de largo; las herramientas Read, Edit y Write no las usan.
  - Antes de cada herramienta que Claude Code "pregunta", el adaptador llama a `session/request_permission`. Manda el `toolCallId`, el título, la entrada (`rawInput`) y, en las ediciones, el contenido con el diff (`oldText` / `newText`). Las opciones son "Always Allow", "Allow" y "Reject".
  - **Lo que la configuración del usuario ya permite** (por ejemplo `Bash(python:*)` en `~/.claude/settings.local.json`) **no pasa por el permiso**: Claude Code lo corre solo. ZeusCode igual lo ve, porque llega como `tool_call` en las actualizaciones de la sesión.
  - El modo de permisos inicial sale de `permissions.defaultMode` del usuario. ZeusCode lo pone en `default` con `session/set_mode` apenas crea la sesión, así las ediciones siempre preguntan aunque el usuario tenga `acceptEdits` en su configuración.
  - `session/new` acepta `_meta.claudeCode.options`, que se mezcla con las opciones de Claude Code. Ahí se puede pasar `settingSources` (ver §9).
- **Por eso, en la 2-A:**
  - **Permisos:** la tarjeta se arma con lo que trae `request_permission`. El diff sale de `oldText` / `newText`, comparado línea a línea con el crate `similar`; para un archivo nuevo se muestra todo en verde. Aceptar responde `allow` y Rechazar responde `reject`. "Permitir siempre" (`allow_always`) aparece como botón chico.
  - **Archivo abierto con cambios sin guardar:** si la edición apunta a una pestaña con cambios sin guardar, la tarjeta lo avisa y el botón pasa a **Guardar y aceptar**. Si se acepta, primero se guarda la pestaña y después se responde `allow`, así Claude edita la versión que el usuario ve. Si se rechaza, la pestaña no se toca.
  - **Después de cada edición** (`tool_call_update` completado, de tipo edit): las pestañas abiertas y **sin cambios** de ese archivo se recargan del disco, y se refrescan el árbol y Git.
  - **Lo que corre sin preguntar** aparece en la línea de la conversación con la marca "permitido por tu configuración de Claude".
  - **Texto sin guardar como contexto:** como Claude lee del disco, si el archivo activo tiene cambios sin guardar al enviar el mensaje, la ficha 📎 lo manda **con su contenido actual**, como recurso embebido en el `prompt`. La ficha dice "(sin guardar)".
  - **Capacidades del cliente en `initialize`:** `fs` desactivado (el adaptador no lo usa), terminal desactivada y `terminal-auth` activado.
- **Cómo se lanza en Windows:** **`node <tools>\acp\node_modules\@zed-industries\claude-agent-acp\dist\index.js`**, sin pasar por `.cmd` ni `cmd /c`. Node se busca en el PATH, igual que en Nuevo proyecto. El proceso de node entra al Job Object, y como los procesos que lanza heredan el Job, Claude Code también queda adentro. **Detener** manda `session/cancel`. Cerrar el chat o ZeusCode termina el proceso.
- **Hilos:** el cliente ACP corre en un hilo propio con un runtime async chico (tokio `current_thread`, o el que pida el crate `agent-client-protocol` 5.9; se confirma en la tarea 0). Se comunica con la interfaz por canales: los eventos van a la UI por un canal que un `cx.spawn` drena, y las respuestas a los permisos vuelven por canales oneshot. **El hilo del agente nunca le pide nada a la interfaz y espera la respuesta**, salvo en los permisos, que esperan sin límite al usuario y se cancelan con Detener. Por eso no puede quedarse trabado.

### 5.4 Errores y casos borde

- **El agente se cae a mitad de una respuesta:** "Claude Code se cerró: {motivo}" y un botón **Reiniciar chat**, que arranca una sesión nueva. La conversación vieja queda visible.
- **Sin proyecto abierto:** el panel pide abrir una carpeta.
- **Cambio de carpeta:** se corta la sesión, se cierra el adaptador y se empieza vacío con la carpeta nueva.
- **Cerrar ZeusCode:** `session/cancel` y se termina el proceso. El Job garantiza que no quede nada.
- **Respuestas largas:** el panel hace scroll solo al final, salvo que el usuario haya subido a leer.
- **Mensaje mientras el agente responde:** el botón Enviar se vuelve **⏹ Detener**. No hay cola de mensajes en la 2-A.
- **Permiso pendiente y Detener, cerrar el chat o cambiar de carpeta:** el permiso se contesta `cancelled` y la tarjeta queda tachada ("cancelado"). Cerrar solo el panel no cancela nada: la tarjeta sigue esperando.
- **Copiar texto:** las burbujas no permiten seleccionar texto en la 2-A. Cada burbuja y cada bloque de código tienen un botón **Copiar**.

## 6. Pruebas

- **Tests del crate `zeus-agent` con un agente falso:** un binario de prueba que habla ACP por stdio y sigue un guion. Cubren:
  - el texto llega en pedazos y en orden;
  - un permiso aceptado responde `allow` y uno rechazado responde `reject`;
  - el diff de la tarjeta sale de `oldText` / `newText`;
  - una herramienta que llega sin permiso se marca "permitido por tu configuración";
  - después de `session/new` se manda `session/set_mode` con `default`;
  - un archivo activo sin guardar viaja como recurso embebido;
  - `NeedsLogin` y `Died` cuando el agente se cae;
  - Detener manda `session/cancel`.
- **Test `#[ignore]` contra el adaptador real** (como el de TypeScript en el Mapa): le pregunta algo trivial a Claude Code en una carpeta temporal y espera texto. Se corre a mano, porque usa la suscripción.
- **Prueba manual de Juan:** pedirle a Claude un cambio chico en un proyecto Next y aceptarlo, otro y rechazarlo, y Detener a mitad de una respuesta.

## 7. Decisiones mías (para que Juan las revise)

- **Ctrl+L** abre el asistente (como en Cursor). Ctrl+I queda libre para más adelante.
- **La versión del adaptador está fija** (0.23.1) y se instala dentro de la carpeta de ZeusCode, no global.
- **Rechazar es el botón por defecto** en los permisos.
- En la 2-A **todo cambio pide permiso**. "Permitir siempre en este chat" solo aparece si el agente lo ofrece.
- El chat vive en memoria. Guardar el historial queda para la 2-B, junto con la lista de chats.
- **Terminal del cliente apagada** en la 2-A: menos superficie. La terminal integrada para el agente llega con los modos (2-C), porque Pistas tiene que poder bloquearla.
- **Las ediciones siempre preguntan** (modo `default` forzado), aunque el usuario tenga `acceptEdits` en su configuración de Claude.
- **"Guardar y aceptar"** cuando una edición pisa una pestaña con cambios sin guardar.
- El diff de la tarjeta se calcula con el crate **`similar`**.
- **Copiar** con botón, sin selección de texto en las burbujas.
- Se lanza con **`node …\dist\index.js`** y no con el `.cmd`.

## 8. Lo que queda para el builder

- **Tarea 0 (spike de 30 minutos, antes de la tarea 1):** el crate `agent-client-protocol` 5.9 conecta con el adaptador real, crea una sesión y recibe un texto. Confirma los nombres de los tipos y el runtime que pide el crate.
- Cómo se dibujan el markdown simple (negrita, `código`, bloques) y el scroll automático en GPUI.
- El ancho inicial del panel (sugerencia: 380 px).

## 9. Decisión de Juan

**Los chats de ZeusCode respetan lo que tu Claude Code ya tiene permitido: opción A** (Juan, 2026-12-14). ZeusCode no pasa `settingSources`: Claude carga la configuración normal del usuario (`CLAUDE.md`, hooks, reglas). Lo permitido por esas reglas corre sin preguntar, pero se muestra en la conversación marcado "permitido por tu configuración de Claude". Las ediciones de archivos **siempre** preguntan (sesión forzada a `default` con `session/set_mode`). La opción B ("todo pregunta", `settingSources: ["project"]`) queda como candidata para la 2-C, con los modos.
