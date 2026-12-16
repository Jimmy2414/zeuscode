# ZeusCode — Terminal expandible, guía de login/repo e importar config (diseño corto)

Fecha: 2026-12-14 · Pedido de Juan, después del Plan 2C. Va como **Plan 2D**, sobre la rama `plan-2c` (todavía no unida a `main`).

## Intención
- Juan no podía agrandar la terminal y no sabía qué comando poner para loguearse ni para vincular un repo, y tuvo que buscarlo afuera. ZeusCode tiene que **enseñar el comando real** en el momento en que hace falta, sin mandar a Google (es la misma idea de la "prueba de los 5 minutos").
- Quiere sentirse en casa al venir de otro editor: un botón para traer la config de Zed, Cursor, VS Code o Antigravity. Por ahora, **lo más fácil**; el resto queda para el final de todo.

## Enfoques
- **A, terminal:** (1) un borde que se arrastra más un botón para maximizar, o (2) solo un botón con 3 alturas fijas. **Elegido: (1)**, porque es lo que ya conoce de VS Code y Zed, y `gpui-component` ya trae `v_resizable`, que usamos en el split horizontal.
- **B, guía:** (1) una tarjeta de pasos dentro del panel de Git, o (2) un asistente aparte (un modal). **Elegido: (1)**: aparece justo donde falló, y se puede abrir también con un botón.
- **C, importar:** (1) solo la apariencia, el tema y el tamaño de letra (lo más fácil), o (2) además los atajos y las extensiones. **Elegido: (1)**, decisión de Juan. El (2) queda para el final.

## A. Terminal expandible
- El panel de abajo (Salida/Terminal) deja de tener 240 px fijos: el borde de arriba se arrastra (`v_resizable`), con un mínimo de 120 px y un máximo de alto total menos 120 px (el editor nunca desaparece).
- En el encabezado del panel, un botón **⤢ Maximizar / ⤡ Restaurar**. Al maximizar, la terminal ocupa todo el centro y el editor se oculta.
- La altura se guarda en `settings.toml` (`bottom_height`) y se recuerda al volver a abrir.

## B. Guía "Conectar con GitHub" en el panel de Git
- Es una tarjeta de pasos. Cada paso muestra **qué es**, en una línea, y **el comando real**, con los botones **Correr en la terminal** (abre o usa la terminal, escribe el comando y lo deja corriendo) y **Copiar**.
- Se muestran solo los pasos que faltan, en orden, detectando el estado:
  1. Carpeta sin Git (`NotARepo`) → `git init` + `git add -A` + `git commit -m "primer commit"`.
  2. Sin identidad (`NeedsIdentity`, o `user.name`/`user.email` vacíos) → `git config --global user.name "Tu Nombre"` y `user.email`. Los campos se completan en la tarjeta y el comando se arma con lo que se escribe.
  3. Sin login → `gh auth login` (se ve con `gh auth status`). Si `gh` no está instalado, el paso dice que el login lo va a pedir la ventana de Git al hacer push, con un link para instalar GitHub CLI.
  4. Sin remoto (`NoUpstream` sin `origin`) → dos opciones: **Crear repo nuevo**, con `gh repo create <nombre-carpeta> --private --source=. --push` (privado por defecto, con una casilla "público"), o **Usar uno que ya existe**: se pega la URL y corre `git remote add origin <URL>`.
  5. Primer envío → `git push -u origin <rama>`.
- **Cuándo aparece:** sola, cuando push, pull o commit fallan con esos errores, y también desde un botón **Conectar con GitHub** en el panel. Cuando ya está todo hecho, muestra "✓ Conectado a <URL de origin>".
- ZeusCode **nunca ve ni guarda tokens**: el login lo hacen `gh` o el Git Credential Manager.
- Los comandos corren **en la terminal visible**, para que se aprendan (es lo mismo que pide §6.5, "Visual sobre la terminal").

## C. Importar config (lo más fácil)
- En la configuración, un botón **Importar de…** que ofrece solo los editores encontrados en la máquina:
  - VS Code `%APPDATA%\Code\User\settings.json`, Cursor `%APPDATA%\Cursor\User\settings.json`, Antigravity `%APPDATA%\Antigravity\User\settings.json`: `workbench.colorTheme` y `editor.fontSize`.
  - Zed `%APPDATA%\Zed\settings.json` (y `~/.config/zed/settings.json`): `theme` (texto, o el objeto `{mode, light, dark}`) y `buffer_font_size`.
- Se traen: **la apariencia** (claro, oscuro o sistema), **el tema** si coincide por nombre con uno de los 21 que trae ZeusCode (sin mayúsculas ni guiones, por ejemplo "Tokyo Night" → tokyonight, "Ayu Dark" → ayu), y si no coincide, solo claro u oscuro según el nombre ("Dark" o "Light"); y **el tamaño de letra del editor** (un setting nuevo, `font_size`).
- Antes de aplicar, muestra lo que va a cambiar ("Tema: Tokyo Night · Letra: 15") con **Aplicar** y **Cancelar**.
- Los archivos de VS Code y Zed son JSON con comentarios y comas al final: se leen con un parser tolerante (JSONC).

## D. Barra de menú arriba (pedido de Juan durante el 2D)
- Hoy abrir una carpeta solo se puede con Ctrl+O, y no se ve en ningún lado. Arriba de todo, una barra con menús desplegables (mismo `DropdownMenu` que la barra de abajo):
  - **Archivo:** Abrir carpeta… (Ctrl+O), **Recientes** (las últimas 8 carpetas, la más nueva primero; si una ya no existe, no aparece), Guardar (Ctrl+S), Cerrar pestaña (Ctrl+W) y Salir.
  - **Ver:** Terminal (mostrar/ocultar), Maximizar panel de abajo, Importar config de….
  - **Git:** Conectar con GitHub.
- Las recientes se guardan en `settings.toml` (`recent_folders`). Decisión mía: 8 carpetas, sin duplicados, y al abrir una sube al primer lugar.

## E. Historial que se entiende (pedido de Juan durante el 2D)
- Hoy los commits del historial no se pueden tocar, así que no se entiende qué pasó en cada uno.
- **Click en un commit** → el centro muestra **qué cambió**: la lista de archivos, con `+N −M` cada uno y su ícono de agregado, modificado, borrado o renombrado. Al tocar un archivo se ve su diff (el mismo `DiffView` del 2C, en verde y rojo) y **Volver** regresa.
- **Hover sobre un commit** → un tooltip que **explica para qué sirve el cambio**, con el mensaje **completo** del commit (asunto + cuerpo, donde normalmente se dice qué arregla), el autor, la fecha y el resumen "3 archivos · +40 −12".
- Decisión mía: en la etapa 1 (sin IA), la explicación es el mensaje del commit. Que la IA explique el commit en palabras simples queda para la etapa 2, que ya enseña.

## F. Seleccionar y copiar en la terminal (pedido de Juan durante el 2D)
- Hoy no se puede seleccionar texto con el mouse.
- **Arrastrar** selecciona (resaltado con el color de selección del tema); **doble click** selecciona una palabra y **triple click**, la línea.
- **Copiar:** Ctrl+Shift+C, o **Ctrl+C cuando hay selección** (sin selección, Ctrl+C sigue cortando el programa, como en Windows Terminal), o **click derecho → Copiar**. **Pegar:** Ctrl+V, Ctrl+Shift+V o click derecho → Pegar.
- La selección se borra al escribir.

## No-objetivos (para el final de todo)
- Atajos de teclado, extensiones, snippets, `tabSize` y la config de la terminal de otros editores.
- Hacer login con OAuth dentro de ZeusCode.

## Lo que queda para el builder
- Cómo se manda el comando a la terminal (escribir en el PTY la línea + Enter).
- El crate para JSONC.
- Tests: detectar los pasos de la guía con un `CommandRunner` falso; mapear temas y leer JSONC con archivos de ejemplo; guardar y cargar `bottom_height` y `font_size`.
