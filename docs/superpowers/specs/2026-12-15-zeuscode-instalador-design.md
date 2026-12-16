# ZeusCode: instalador y componentes que faltan

## Por qué
Juan quiere compartir ZeusCode con amigos para que le den feedback. Hoy solo existe el `.exe` que se compila en su PC. Cuando el repo pase a público, el instalador se descarga desde las *Releases* de GitHub del mismo repo.

Decisión de Juan: **el instalador instala solo ZeusCode**. Lo que falta (Node, Git, Arduino) lo **detecta ZeusCode**, que te dice qué falta y te ofrece bajarlo.

## Objetivos
- `ZeusCode-Setup-<versión>.exe` (Inno Setup):
  - por usuario, sin pedir admin, en `%LOCALAPPDATA%\Programs\ZeusCode`;
  - acceso directo en el menú Inicio (y en el escritorio, opcional);
  - desinstalador en "Agregar o quitar programas";
  - abre ZeusCode al terminar.
  - **Página de casillas (pedido de Juan):** "¿Qué querés que baje ZeusCode?" con ☑ Node.js, ☑ Git (con Bash), ☑ Arduino (AVR + Pico) y ☑ Claude Code, todas tildadas por defecto.
    - Al terminar, el instalador abre `zeuscode.exe --components node,git,arduino,claude` con lo elegido.
    - ZeusCode abre Componentes, saltea lo que ya está instalado y baja el resto, con progreso y verificación del hash.
    - El instalador no baja nada por su cuenta: una sola implementación de descarga, en ZeusCode.
- Dentro de ZeusCode, un panel **Componentes** (Ver → Componentes, y en la paleta) que lista Node.js, Git (con Bash), arduino-cli (con los cores AVR y RP2040) y Claude Code.
  - Cada fila muestra ✓ "instalado (versión, de dónde)" o ✗ "falta".
  - El botón **Descargar** baja la versión portable oficial a `%LOCALAPPDATA%\ZeusCode\tools\<componente>`.
- Avisos en el lugar donde hace falta, con el mismo botón:
  - el Asistente sin Node (hoy dice "instalá Node": pasa a ofrecer **Descargar Node**);
  - el panel de Git sin git;
  - ▶ de Arduino sin arduino-cli;
  - la terminal sin Bash.
- ZeusCode agrega `tools\*` al PATH de los procesos que lanza. Si el usuario ya tiene su propio Node o Git, se usan los suyos (primero el PATH del usuario).
- Una release en GitHub (`v0.1.0`) con el Setup. Queda privada hasta que el repo sea público.

## No objetivos
- No firmar el `.exe` (cuesta un certificado pago). Al instalar aparece el aviso de SmartScreen; la release explica "Más información → Ejecutar de todos modos".
- No hay instalador "todo incluido" sin internet.
- No hay actualización automática.
- El driver CH340 sigue como está diseñado: aparte y con admin.

## Anti-objetivos
- Bajar algo sin que el usuario lo pida: cada descarga empieza con su botón.
- Bajar algo sin verificar: cada archivo se comprueba con su **SHA-256** fijo antes de descomprimir. Si no coincide, se borra y se avisa.
- Pisar las instalaciones del usuario: todo va dentro de la carpeta de ZeusCode.

## Enfoques considerados
1. **Instalador solo de ZeusCode + descargas desde ZeusCode** (elegido por Juan).
2. Un instalador que también baja Node, Git y Arduino: descartado, Juan prefiere que lo resuelva ZeusCode.
3. Todo incluido sin internet: descartado (más de 500 MB, y para amigos con internet no vale la pena).

## Cómo funciona (lo que se decide acá)
- **Versiones fijas** en el código, con su URL oficial y su SHA-256: Node.js LTS (zip win-x64 de nodejs.org), Git for Windows (PortableGit de GitHub) y arduino-cli (zip de GitHub). Los cores AVR y RP2040 se instalan después con `arduino-cli core install`.
  - Cambiar de versión es cambiar una constante y su hash.
  - Las versiones y los hashes exactos se anotan en el plan, verificados contra las páginas oficiales.
- **Descarga:** en segundo plano, con progreso en la fila; se puede cancelar. Va a un temporal, se verifica el hash y recién después se descomprime y se mueve a `tools\`.
- **Detección** (fuera del hilo de la UI), en este orden:
  1. el PATH del usuario;
  2. `tools\` de ZeusCode;
  3. para Git, también `C:\Program Files\Git`.
- **Claude Code:** sigue con su instalación oficial (la línea que ya escribe en la terminal); en Componentes aparece igual, con ese botón.
- **Inno Setup:** el script vive en `installer\zeuscode.iss` y se arma con `script\installer.cmd`, que compila en release y corre `iscc`. La versión sale de `Cargo.toml`.

## Restricciones
- Todo lo de red y disco va fuera del hilo de la UI.
- Los textos van por `t`/`tf` en es y en.
- Tests de lo que no depende de la red: elegir la URL, verificar el hash, el orden de detección, el armado del PATH.
- Una prueba real de cada descarga, manual o con un test `#[ignore]`.

## Lo que queda a quien lo construya
- La librería para HTTP y para descomprimir: lo más chico que alcance (por ejemplo `ureq` y `zip`). PortableGit se descomprime solo (`-y -o<dir>`).
- Cómo se ve el panel Componentes, con el estilo de la página.

## Decisiones mías (Juan puede corregirlas)
- Instalar en `%LOCALAPPDATA%\Programs\ZeusCode`, como VS Code, sin admin.
- Verificar el SHA-256 de cada descarga.
- La primera release es `v0.1.0` y queda privada hasta que el repo sea público.
