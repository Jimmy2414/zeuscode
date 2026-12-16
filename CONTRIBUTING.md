# Contribuir a ZeusCode

¡Gracias por sumarte! *(English below.)*

## Compilarlo
Necesitás Windows 10/11, [Rust](https://rustup.rs) (stable, con las herramientas de MSVC: "Desktop development with C++" de Visual Studio Build Tools), Git y Node.js.

```bat
git clone https://github.com/Jimmy2414/zeuscode
cd zeuscode
script\build.cmd build --release -p zeus-app
target\release\zeuscode.exe
```

`script\build.cmd` prepara el entorno de MSVC y llama a `cargo` con lo que le pases.

## Tests y estilo
```bat
script\test.cmd                                                  :: todos los tests
script\build.cmd clippy --release --workspace --all-targets -- -D warnings
```
- **Tests primero:** cada cambio de comportamiento trae su test (`crates/*/tests`). La lógica pura va en `crates/zeus-app/src/model`, la interfaz en `crates/zeus-app/src/ui`.
- **Textos de la interfaz:** nunca escritos en el código; van en `crates/zeus-core/locales/es.toml` y `en.toml` (las claves nuevas, al final) y se agregan al test `ai_keys_exist_in_both_languages`.
- **No bloquear la interfaz:** disco, red y procesos van en segundo plano.
- **Seguridad:** nunca guardar ni mostrar claves o tokens; la IA solo por las herramientas oficiales (ACP).

## Cómo se organiza
| Crate | Qué hace |
|---|---|
| `zeus-app` | La ventana (GPUI), los paneles y la lógica de la interfaz |
| `zeus-agent` | El cliente ACP que habla con Claude Code |
| `zeus-debug` | El depurador de Node (inspector) |
| `zeus-git` | Git: estado, commits, ramas, worktrees, checkpoints |
| `zeus-lsp` | Errores en vivo y autocompletado |
| `zeus-board` | Arduino y Pico (arduino-cli) |
| `zeus-terminal` | La terminal |
| `zeus-core` | Lo compartido: textos (i18n), procesos, log, almacén de secretos |

## Mandar un PR
1. Abrí o tomá un issue (los **good first issue** son ideales para arrancar).
2. Rama nueva, cambios chicos y enfocados, tests en verde y clippy limpio.
3. PR con qué cambia y cómo probarlo. El CI corre los tests en Windows.

---

## English
Thanks for helping! Build with `script\build.cmd build --release -p zeus-app` (Windows, Rust stable + MSVC, Git, Node). Run `script\test.cmd` and clippy with `-D warnings` before a PR. UI strings live in `crates/zeus-core/locales/{es,en}.toml`; pure logic in `zeus-app/src/model` with tests in `crates/*/tests`. Never store or show secrets. Small, focused PRs; issues labeled **good first issue** are a good start.
