# ⚡ ZeusCode

**Editor de código liviano para Arduino, Raspberry Pi Pico y JavaScript/TypeScript, con una IA que enseña.**
Hecho en Rust con GPUI (el motor de Zed): abre al instante y usa poca memoria.

![ZeusCode](docs/images/depurador.png)

## ¿Qué trae?
- **Arduino y Pico:** ▶ compila y sube con un click, monitor serie y errores marcados en la línea.
- **JS/TS:** errores en vivo, autocompletado, `console.log` al lado de la línea, Nuevo proyecto (Next.js o Vite) y plantillas.
- **IA con tu suscripción de Claude Code** (por ACP; ZeusCode nunca ve tus tokens):
  - varios chats a la vez con historial y un **tablero de agentes**;
  - pegar capturas, elegir modelo y **volver atrás** lo que hizo el agente;
  - **modos 🎓 Pistas / 🧭 Guiado / ⚡ Directo**: en Pistas la IA te enseña y no escribe la solución;
  - **🐞 Explicar**: te dice por qué falla una línea y te da opciones.
- **Depurador de JS** como en Visual Studio: F9, F5, F10, F11, variables y pila de llamadas.
- **Para trabajar:** terminal, Git con asistente de PR, servidores locales, Supabase (desde tus migraciones), cliente de API (`.http`), Linear, tests de lo que cambió y un checklist de buenas prácticas.

| | |
|---|---|
| ![Editor](docs/images/editor.png) | ![Cliente de API](docs/images/cliente-api.png) |

## Instalarlo
1. Bajá el instalador de la [última versión](https://github.com/Jimmy2414/zeuscode/releases/latest) (`ZeusCode-Setup-x.y.z.exe`).
2. Si Windows muestra **"Windows protegió su PC"**, tocá *Más información → Ejecutar de todos modos* (todavía no está firmado).
3. Elegí qué querés que baje (Node.js, Git, Arduino, Claude Code): solo lo que te falte.

Por ahora es **solo para Windows**.

## Feedback
¡Nos sirve muchísimo! Desde ZeusCode: **Ayuda → Reportar un problema** (adjunta la versión y el log) o **Sugerir una idea**. También podés abrir un [issue](https://github.com/Jimmy2414/zeuscode/issues) o escribir en [Discussions](https://github.com/Jimmy2414/zeuscode/discussions).

## Contribuir
Mirá [CONTRIBUTING.md](CONTRIBUTING.md): cómo compilarlo, correr los tests y mandar un PR. Los issues con la etiqueta **good first issue** son un buen lugar para empezar.

## Estado y limitaciones
- Windows 10/11 x64. macOS y Linux: más adelante.
- El instalador no está firmado (aparece el aviso de SmartScreen).
- La IA necesita [Claude Code](https://claude.com/claude-code) instalado y con sesión (tu suscripción).
- Falta probarlo a fondo con placas reales en PCs limpias: si tenés un Nano o una Pico, tu feedback vale oro.

## Licencia
[GPL-3.0](LICENSE).
