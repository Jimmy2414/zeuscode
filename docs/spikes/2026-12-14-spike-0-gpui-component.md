# Spike 0 — gpui-component en Windows

Fecha: 2026-12-14 · Máquina: Windows 11, 16 GB RAM, 12 hilos · Toolchain: Rust stable MSVC (VS Community 2026, MSVC 14.52)

## Qué se probó
- Repo: `https://github.com/longbridge/gpui-component`, rev **`8a76aa0874f3e4c43236b024b63a66df1a17d5da`**.
- `cargo build --release -p example-editor`: 21 min 38 s la primera vez; el `.exe` pesa 87 MB.
- Archivo de prueba `big.ts`: **200 000 líneas, 11.9 MB**.

## Resultados
| Criterio | Objetivo | Resultado |
|---|---|---|
| RAM base (editor abierto, sin archivo grande) | < 200 MB | **130 MB** (privada 104 MB) ✅ |
| Abrir `big.ts` | < 3 s | "va re bien" (Juan, a ojo) ✅ |
| Scroll de punta a punta y escritura al final | sin trabarse | fluido (Juan) ✅ |
| RAM con `big.ts` abierto | — | **129 MB** (privada 99 MB) |
| Diagnósticos LSP en la línea | el error se ve | ⚠️ no se pudo probar con un servidor real (ver abajo) |

## Hallazgo: el "soporte LSP" es una interfaz, no un cliente
gpui-component expone traits (`CompletionProvider`, `HoverProvider`, `CodeActionProvider`, diagnósticos) y el ejemplo los llena con datos falsos (`ExampleLspStore`). **No trae un cliente LSP** que lance `clangd` o `typescript-language-server` y hable JSON-RPC por stdio. Ese cliente es trabajo de ZeusCode (Plan 2), sobre `zeus-lsp` y su `ProcessSpawner`.

## Problemas del entorno (no de gpui-component)
- Git Bash tapa `link.exe` de MSVC con el `link` de coreutils. **Compilar desde PowerShell/cmd dentro de `vcvars64.bat`** (con `C:\Program Files (x86)\Microsoft Visual Studio\Installer` en el PATH para que `vcvars` encuentre `vswhere`).
- Rust no detectó solo el `link.exe` de VS 2026: hace falta el entorno de `vcvars64`.

## Decisión
**A — gpui-component** (rev fijado arriba). Criterio cumplido salvo el LSP real, que se mueve al Plan 2 como tarea explícita.
