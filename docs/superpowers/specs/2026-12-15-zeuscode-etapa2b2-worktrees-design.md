# ZeusCode 2-B.2: acompañar los worktrees que decide Claude Code

## Por qué
Juan usa 2 o 3 chats a la vez, cada uno sobre cosas distintas. Pidió que **la propia sesión decida** si trabaja en una copia aislada (worktree), y que ZeusCode no la imponga. Claude Code ya lo hace de fábrica: tiene herramientas para entrar y salir de un worktree y las copias viven en `<proyecto>\.claude\worktrees\<nombre>`, cada una con su propia rama. Hoy ZeusCode no se entera de nada de eso.

Juan eligió **acompañar, una sola forma** ("dale que acompañe… más adelante vemos si eso no alcanza").

## Objetivos
- Saber qué chat está trabajando en una copia: `🌳 <rama>` en su fila de la lista 💬 Chats y en el encabezado del Asistente.
- Ver lo que cambió en esa copia sin salir de ZeusCode.
- Traer los cambios a la rama de Juan con un click ("Unir a mi rama"), o tirarlos ("Descartar").
- Que las copias no ensucien el árbol, el Mapa ni Buscar.

## No objetivos
- ZeusCode **no crea** worktrees ni le dice a Claude cuándo usarlos.
- No hay aceptar o rechazar bloque por bloque (eso iría en otra etapa, si hace falta).
- No se corre el servidor de desarrollo dentro de la copia; ▶ sigue corriendo el proyecto de Juan.
- No se manejan worktrees creados a mano fuera de `.claude\worktrees`.

## Anti-objetivos (sería un fracaso aunque funcione)
- Perder trabajo: unir no puede dejar el repo de Juan a medio unir sin que él lo sepa, y descartar nunca borra sin preguntar.
- Tocar los archivos de Juan mientras el chat trabaja en su copia: las pestañas abiertas no se recargan por ediciones hechas en la copia.

## Enfoques considerados
1. **Acompañar lo que decide Claude** (elegido): detectar la copia por las rutas que edita el chat y ofrecer ver, unir y descartar.
2. ZeusCode crea siempre una copia por chat: descartado, va contra "que lo decida la sesión", y cada copia necesita su `node_modules` y su puerto.
3. Un interruptor "trabajar aislado" al crear el chat: descartado, decidiría Juan en lugar de la sesión.

## Cómo funciona

### Detectar la copia de un chat
- Un chat **está en una copia** cuando una de sus herramientas toca un archivo dentro de `<raíz>\.claude\worktrees\<nombre>\`. Cuentan los diffs de una edición y las rutas de lectura o escritura que se puedan sacar del detalle.
- También cuando termina una herramienta llamada `EnterWorktree`: en ese momento ZeusCode lee `git worktree list --porcelain` (fuera del hilo de la UI) y asigna al chat la copia nueva bajo `.claude\worktrees`, es decir, la que no estaba antes.
- Un `ExitWorktree` terminado vuelve a leer la lista. Si la copia ya no existe, el chat deja de mostrar 🌳.
- Si el historial retomado (`session/load`) tiene esas herramientas, también cuentan: así el 🌳 vuelve aunque el índice se haya perdido. La detección sí corre durante el replay, pero sin otros efectos.
- La rama sale de `git worktree list --porcelain` (`branch refs/heads/<rama>`).

### Lo que se guarda
- `ChatMeta.worktree: Option<String>`: la ruta de la copia, relativa a la raíz. Va con `#[serde(default)]`, así los índices viejos siguen cargando.
- Nada más. La rama se vuelve a leer de git cada vez.
- Al abrir la carpeta, se borra el `worktree` de los chats cuya copia ya no existe.

### Lo que se ve
- **Fila del chat:** `🌳 <rama>` en lugar de "Claude" en el texto de la derecha, salvo cuando el punto dice "te necesita", "listo" o "se cortó" (esos ganan). El tooltip muestra la ruta.
- **Encabezado del Asistente:** debajo del título, `Claude Code · 🌳 <rama>`.
- **Una barra fina** arriba del composer, solo en un chat con copia y sin un turno corriendo:
  `🌳 Trabajando en una copia (rama <rama>) · 3 archivos cambiados   [Ver cambios] [Unir a mi rama] [Descartar]`
  El "3 archivos" sale de `git status` de la copia más `git diff --name-only <base>...<rama>`, leído al terminar cada turno.

### La rama en la barra de estado (pedido de Juan al aprobar)
- Abajo, al lado de la píldora ▶ (run dev), siempre se ve `⎇ <rama actual>` del proyecto abierto: la de la raíz, no la de un chat.
- Se actualiza cuando el panel de Git se refresca (al cambiar de rama, unir, commitear, abrir la carpeta). Sin repo git no se muestra.
- Un click abre el panel de Git.

### Ver cambios
- Abre la vista grande del diff (la de la 2-B) en **modo solo lectura**: sin Aceptar ni Rechazar, solo ✕ y navegación por bloques.
- Muestra todos los archivos que cambiaron respecto de la rama de Juan: lo commiteado en la rama de la copia desde el punto en común, más lo que esté sin commitear en la copia.

### Unir a mi rama
1. Si la copia tiene cambios sin commitear, ZeusCode hace un commit ahí: `git -C <copia> add -A` y `commit -m "Chat: <título del chat>"`.
2. Si Juan tiene cambios sin guardar en pestañas, o cambios sin commitear en su repo que choquen con los archivos a unir, se frena y le dice cuáles son. Nunca une encima de trabajo sin guardar.
3. En la raíz corre `git merge --no-ff <rama> -m "Unir chat: <título>"`.
4. **Si hay conflictos:** `git merge --abort`. El repo de Juan queda igual que antes, y el aviso dice: "No se pudo unir: estos archivos chocan: … Pedile al chat que los resuelva". Se ofrece un botón **"Pedírselo al chat"**, que escribe en el composer: "Traé los últimos cambios de <rama de Juan> a tu rama y resolvé los conflictos en: …".
5. Si salió bien: se recargan las pestañas sin cambios y el árbol (como después de cambiar de rama), Git se refresca, y la barra pasa a "Unido ✓". La copia queda (Claude puede seguir), con un botón **"Borrar la copia"**.

### Descartar / Borrar la copia
- Primero pregunta: "Se borra la copia y la rama <rama> con todo lo que no uniste".
- Después corre `git worktree remove --force <copia>` y `git branch -D <rama>`, fuera del hilo de la UI.
- No se puede con un turno corriendo (el botón se deshabilita con un tooltip que explica por qué).

### Que no ensucien
- El árbol, el Mapa, Buscar y el contador de Git ignoran `.claude\worktrees\`. Git ya lo hace si está en el `.gitignore` del proyecto. Si no está, ZeusCode **no** toca el `.gitignore` de Juan: solo lo oculta en sus vistas.
- Las ediciones del chat dentro de la copia nunca recargan pestañas de la raíz (hoy ya es así, porque las rutas son distintas).

## Restricciones
- Todo git y todo acceso a disco va fuera del hilo de la UI, por `zeus-git` con `SystemRunner`.
- Cada acción nueva de git tiene test en `zeus-git/tests` con un repo real temporal, como `branches.rs`.
- Los textos van por `t`/`tf` en es y en.
- Siguen las reglas de seguridad de 2-A: ZeusCode no aprueba nada en nombre de Juan y las herramientas de Claude piden permiso como siempre.

## Lo que queda a criterio de quien lo construya
- Qué tan seguido se refresca el "N archivos cambiados" (al terminar cada turno alcanza).
- Cómo se ve exactamente la barra, con el estilo de la página: tokens del plan "UI como la página".
- El orden de las tareas del plan.

## Decisiones mías (Juan puede corregirlas)
- Detectar la copia por la carpeta `.claude\worktrees\` y por `EnterWorktree`, en lugar de preguntarle a Claude.
- "Unir" hace un commit automático de lo pendiente en la copia, con el título del chat como mensaje.
- Con conflictos se aborta la unión, en vez de dejar el repo a medio unir para resolverlo a mano.
- Después de unir, la copia no se borra sola.
