# Issue #1 — MVP v1: buscador de archivos RoyoFind (índice de nombres, CLI, watcher y GUI mínima)

> **Sustituida por la issue #3 (rev. 4).** El contrato vigente de la misión 1 es
> [`003-mvp-rev4.md`](003-mvp-rev4.md) (17 criterios de aceptación). Este documento se
> conserva como antecedente histórico del primer contrato (10 criterios).

**Title:** MVP v1: buscador de archivos RoyoFind (índice de nombres, CLI, watcher y GUI mínima)

**Labels:** `status:ready`, `priority:high`

## Objetivo

Construir el MVP v1 de RoyoFind en Rust para Windows: índice local de nombres de archivo, CLI `busca`, watcher de frescura y GUI mínima en español usable sin consola, según `docs/PLAN.md` y `docs/UI.md` (fases F0–F2). La búsqueda de contenido (Tantivy/PDF) queda fuera de esta misión.

## Criterios de aceptación

| ID | Criterio | Verificación |
| --- | --- | --- |
| AC-1 | El proyecto compila en release MSVC (`cargo build --release` produce `target\release\busca.exe`) y `scripts\verify.cmd` pasa en verde: `fmt --check`, `clippy --all-targets -- -D warnings`, `test`. | `scripts\verify.cmd` (comandos declarados en `.pi/engineering-team/config.json`) |
| AC-2 | `busca indexar` recorre las raíces configuradas (por defecto perfil del usuario sin AppData + raíces extra de `%APPDATA%\RoyoFind\config.toml`), poda las exclusiones por defecto, no sigue junctions/symlinks de directorio (sí atraviesa Cloud Files), soporta rutas >260 y nombres WTF-8, y escribe `names.idx` de forma atómica con cabecera, versión y checksum; un índice corrupto o de versión desconocida falla con error claro y sin panic. | Tests unitarios e integración con corpus sintético temporal (incluye corrupción, junction y rutas largas) |
| AC-3 | `busca <consulta>` exige todos los términos en el nombre base, plegado minúsculas+acentos (NFC/NFD equivalentes), `--exacto`, frases entre comillas, filtros `ext:`, `tamano:`, `fecha:`, `ruta:`, `--json` con esquema estable, `--solo-rutas`, ranking determinista y códigos de salida 0/1/2. | Tests unitarios y de integración con corpus sintético |
| AC-4 | `busca bench --sintetico --registros 500000 --json` genera un índice temporal con rutas ficticias y reporta p50/p95 de motor y CLI, RSS y tamaño; en caliente: p95 del motor < 50 ms, p95 del proceso CLI < 150 ms, índice ≤ 200 MB. | `busca bench --sintetico --registros 500000 --json` |
| AC-5 | `busca vigilar` hace reconciliación inicial completa y luego watcher con debounce ~500 ms: crear, modificar, borrar y renombrar se refleja en ≤ 2 s sin rebuild completo; rename de directorio rescanea el subárbol; overflow de buffer dispara reconciliación; lock exclusivo de escritor y snapshot atómico. | Tests de integración (create/rename/delete, convergencia) + revisión de código |
| AC-6 | `busca.exe` sin argumentos abre la GUI `RoyoFind` (egui/eframe, ~960×640 redimensionable): campo de búsqueda enfocado con `✕` para limpiar, ubicación, pestañas `Todo \| PDF \| Word \| Texto`, lista con icono/nombre resaltado/carpeta/tamaño/fecha y columnas alineadas, scrollbar única, fila seleccionada con botones `Abrir` y `Carpeta`, doble clic/Enter abre archivo, `Carpeta` abre el explorador, `Esc` limpia, navegación con flechas, pie `Mostrando N de M · Doble clic para abrir` y estado `Índice al día · N archivos` / `Actualizando índice…`; sin checkbox de búsqueda en contenido en esta misión. | Tests de helpers/estado + arranque manual documentado en `docs/UI.md` |
| AC-7 | Primer arranque sin índice: la GUI indexa automáticamente sin terminal, sin administrador y sin bloquear la ventana, muestra progreso y habilita la búsqueda al terminar; si el índice existe, carga rápido. `busca estado` informa raíces, nº registros, generación, timestamp, tamaño y advertencias. | Test de flujo/primer arranque + ejecución manual de `busca estado` |
| AC-8 | Configuración por `%APPDATA%\RoyoFind\config.toml` (raíces, exclusiones, extensiones) con defaults del plan (AppData, .git, node_modules, target, vendor, .venv, .rustup, .cargo, .cache, .npm, .bun, $Recycle.Bin, System Volume Information, Temp, cachés y autoexclusión del índice); índice en `%LOCALAPPDATA%\RoyoFind`. | Tests de parser/config y walker |
| AC-9 | Sin red, sin telemetría, sin credenciales. Nunca se abren/leen placeholders cloud para contenido; apertura de archivo/carpeta con API de Windows usando la ruta original; fixtures y tests solo sintéticos, sin rutas personales; `.gitignore` excluye `target/`, índices y worktrees. | Revisión de código y tests del predicado de atributos cloud |
| AC-10 | Documentación actualizada (`README.md`, `docs/PLAN.md`, `docs/UI.md`) si cambia algo, `cargo build --release` sin warnings, cambios limitados al repo `RoyoFind` y QA cubre los 10 criterios. | Revisión de QA y build release |

## Restricciones

- Rust stable MSVC, un crate `royofind` y binario `busca` (`busca.exe`); Windows 10/11 x86_64; sin administrador.
- Implementar F0–F2 de `docs/PLAN.md`; no contradecir las decisiones técnicas zanjadas (mmap propio, ruta original WTF-8 vs plegada, walker Windows propio, watcher por resolución de estado, atomicidad).
- No modificar `.pi/engineering-team/config.json` durante la misión (la política de verificación se congela en `team_start`).
- No incluir datos personales, rutas reales ni fixtures reales en el repo público.
- Interfaz y mensajes en español; la GUI no muestra terminal ni configuración avanzada.
- No tocar el repositorio padre que contiene la carpeta del proyecto.

## Fuera de alcance

- Búsqueda en contenido (Tantivy), extracción PDF/TXT/MD/DOCX, snippets y `busca --texto` (misión 2 / F3).
- OCR, búsqueda semántica, vectores.
- USN Journal/MFT, índice de carpetas, unidades de red, binarios/comprimidos.
- Bandeja del sistema, autostart con Windows, instalador firmado, configuración visual de raíces.
- Despliegue en VPS/Linux.

## Aclaraciones

- **Alcance de la misión** El MVP entrega búsqueda por nombre usable por el equipo sin consola; el contenido va en un issue posterior.
- **Formato del índice** mmap propio con escritura atómica y validación estricta; no DB embebida.
- **Raíces por defecto** perfil del usuario sin AppData + raíces extra de la config; la etiqueta de la GUI muestra `Todo (perfil y proyectos)` cuando hay raíz extra configurada y `Todo (perfil)` si no.
- **Benchmark** el gate de rendimiento se verifica con el corpus sintético versionado (`busca bench --sintetico`), sin datos personales; el golden real (37 PDF / 25 hits) es verificación manual del owner fuera del repo.
- **Verificación** los comandos automatizados son los de `.pi/engineering-team/config.json` ejecutados vía `scripts\verify.cmd`.
