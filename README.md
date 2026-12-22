# RoyoFind

Buscador de archivos nativo para Windows escrito en Rust. Indexa nombres de archivo y, en una fase posterior, contenido de documentos (PDF, TXT, Markdown y DOCX), sin depender de Windows Search ni de servicios externos.

La interfaz está pensada para que cualquier persona del equipo pueda usarla sin consola: se abre una ventana, se escribe y se abre el resultado.

## Estado

Proyecto en fase de diseño aprobado y arranque de la primera misión de ingeniería. El plan vigente está en [`docs/PLAN.md`](docs/PLAN.md).

| Documento | Contenido |
|---|---|
| [`docs/PLAN.md`](docs/PLAN.md) | Plan técnico consensuado (rev. 3): alcance, arquitectura, fases, puertas y riesgos |
| [`docs/UI.md`](docs/UI.md) | Especificación de la ventana de búsqueda y estados |
| [`docs/ui/mockup.png`](docs/ui/mockup.png) | Mockup visual de referencia |
| [`docs/handoffs/2026-12-22-inicio-royofind-handoff.md`](docs/handoffs/2026-12-22-inicio-royofind-handoff.md) | Traspaso de la sesión de planificación a la sesión de construcción |
| [`docs/issues/001-mvp-nombres.md`](docs/issues/001-mvp-nombres.md) | Copia versionada del issue #1 (MVP de nombres) |

## Estructura prevista

- `src/` — crate `royofind`; binario `busca` (`busca.exe`).
  - Sin argumentos: abre la ventana gráfica (GUI).
  - Con argumentos: CLI (`busca indexar`, `busca <consulta>`, `busca vigilar`, `busca estado`, `busca --texto ...` en fase 2).
- `scripts/verify.cmd` — verificación local (fmt, clippy, tests) con el toolchain Rust MSVC.
- `.pi/engineering-team/config.json` — política de verificación automatizada para Pi Engineering Team.

## Requisitos de desarrollo

- Windows 10/11 x86_64.
- Rust stable `x86_64-pc-windows-msvc` con Visual Studio Build Tools y Windows SDK.
- En Git Bash, anteponer el toolchain al `PATH`:
  ```bash
  export PATH="$HOME/.cargo/bin:$PATH"
  ```
- Verificación:
  ```bash
  cargo fmt --check
  cargo clippy --all-targets -- -D warnings
  cargo test
  ```
  o directamente `scripts\verify.cmd` desde `cmd.exe`.

## Privacidad

El índice y la configuración se guardan en el perfil local del usuario (`%LOCALAPPDATA%\RoyoFind` y `%APPDATA%\RoyoFind`). La aplicación no usa red, no envía telemetría y no descarga archivos en la nube (Dropbox/OneDrive) para indexarlos.
