# Issue #3 — MVP v1: buscador de archivos RoyoFind (índice de nombres, CLI, watcher y GUI mínima) — contrato consolidado rev. 4

**Title:** MVP v1: buscador de archivos RoyoFind (índice de nombres, CLI, watcher y GUI mínima) — contrato consolidado rev. 4

**Estado:** contrato vigente de la misión 1. Sustituye a [`001-mvp-nombres.md`](001-mvp-nombres.md) (issue #1), que queda como antecedente histórico.

## Objetivo

MVP v1: buscador de archivos RoyoFind (índice de nombres, CLI, watcher y GUI mínima) — contrato consolidado rev. 4.

Consolida la issue #1 (contrato antiguo, 10 criterios) y su anexo #2 «revisión 4» aprobada, con los 17 criterios de aceptación y AC-6 corregido (pestañas enumeradas con comas). Conserva restricciones, aclaraciones y fuera de alcance de #1 salvo las enmiendas explícitas de la rev. 4: AC-11 a AC-17 nuevos; AC-9 añade aviso antes de posible descarga cloud por apertura voluntaria; AC-13 exige definir el esquema JSON antes de BUILD; AC-14 separa objetivos nuevos no eliminatorios de los umbrales obligatorios AC-4/AC-5; AC-16 exige `RoyoFind-v1.0.0-win64.zip` portable.

## Criterios de aceptación

| ID | Criterio | Verificación |
| --- | --- | --- |
| AC-1 | Rust stable MSVC Windows 10/11 x86_64, crate `royofind` y binario `busca`. `cargo build --release` genera `target/release/busca.exe` sin advertencias. | `scripts\verify.cmd`: `fmt --check`, `clippy --all-targets -- -D warnings` y `test`; build release. |
| AC-2 | `busca indexar` recorre perfil sin AppData y raíces extra, aplica exclusiones, no sigue junctions, symlinks de directorio ni mount points; atraviesa Cloud Files. Rutas largas y originales WTF-8, plegado separado. `names.idx` mmap propio, escritura atómica con sync y rename, magic, versión, límites y checksum; corrupción o versión desconocida sin panic. | Corpus temporal sintético, rutas >260, Unicode, junction y corrupción. |
| AC-3 | AND sobre nombre base, minúsculas y acentos NFC/NFD, `--exacto`, frases, `ext:`, `tamano:`, `fecha:`, `ruta:`, `--json` estable, `--solo-rutas`, ranking determinista y salidas 0/1/2. | Pruebas unitarias y CLI sintéticas. |
| AC-4 | 500000 registros sintéticos temporales, p50/p95 motor y proceso CLI, RSS y tamaño. En caliente p95 motor < 50 ms, CLI < 150 ms, índice ≤ 200 MB. Motor < 30 ms deseable. | `busca bench --sintetico --registros 500000 --json` e informe reproducible. |
| AC-5 | `busca vigilar` reconcilia al inicio, debounce ~500 ms, altas, modificaciones, bajas y renombres visibles en ≤ 2 s sin reconstrucción completa por evento. Renombre de directorio rescanea subárbol; overflow reconcilia. Lock exclusivo y snapshot atómico. | Integración con eventos, convergencia y revisión. |
| AC-6 | `busca.exe` sin argumentos abre RoyoFind en español sin terminal, egui/eframe ~960×640 redimensionable, búsqueda inmediata enfocada con ✕ para limpiar, ubicación, pestañas Todo, PDF, Word y Texto, lista con icono, nombre resaltado, carpeta, tamaño y fecha alineados, scrollbar única, fila seleccionada con Abrir y Carpeta, doble clic o Enter abre archivo, Carpeta abre Explorador, Esc limpia, flechas navegan, pie «Mostrando N de M · Doble clic para abrir» y estado «Índice al día · N archivos» o «Actualizando índice…»; sin checkbox de búsqueda en contenido en esta misión. | Tests de helpers y estado más arranque manual documentado en `docs/UI.md`. |
| AC-7 | Primer arranque sin índice: indexación automática en segundo plano sin consola ni administrador, ventana responsiva con progreso y búsqueda al terminar. Con índice, carga rápida. `busca estado` muestra raíces, registros, generación, timestamp, tamaño y advertencias. | Primer arranque, reapertura y `busca estado`. |
| AC-8 | `%APPDATA%\RoyoFind\config.toml` configura raíces, exclusiones y extensiones; defaults de #1 completos y autoexclusión del índice en `%LOCALAPPDATA%\RoyoFind`. | Pruebas de configuración y walker. |
| AC-9 | Local, sin red, telemetría ni credenciales. No abrir ni leer placeholders durante indexación. Avisar antes de una posible descarga por apertura voluntaria. API Windows sobre ruta original. Solo fixtures sintéticos; excluir target, índices y worktrees de Git. | Revisión de privacidad, atributos cloud y aviso de apertura. |
| AC-10 | Actualizar README.md, docs/PLAN.md, docs/UI.md y fuente de la issue; solo RoyoFind, sin modificar política congelada. QA independiente de los 17 criterios. | Matriz con evidencia por AC, release sin warnings y limitaciones conocidas. |
| AC-11 | La GUI inicia vigilancia autónoma sin ejecutar `busca vigilar` a mano, recupera cambios pendientes y coordina un solo escritor entre procesos. Mantiene búsquedas y resultados disponibles desde el último índice válido mientras actualiza. | Reapertura con cambios y concurrencia GUI/CLI. |
| AC-12 | Sin reescrituras completas por evento; convergencia después de 100 eventos aleatorios y recuperación tras interrupciones. | Comparar con inventario sintético de referencia, medir escrituras y reiniciar tras interrupción. |
| AC-13 | Diferenciar coincidencias literales y aproximadas. El modo exacto nunca ofrece aproximaciones. Definir esquema JSON antes de BUILD. | Casos PL0001 frente a PL0011, modo exacto y contrato JSON. |
| AC-14 | Medir apertura con índice, respuesta visual, indexación inicial, RSS del motor y CPU en reposo. Objetivos < 1 s, < 150 ms, < 60 s para 500000 archivos, < 200 MB y < 1 % respectivamente. No hacer eliminatorios los objetivos nuevos sin medir en el equipo de referencia. | Informe con entorno, método y mediciones, separado de los umbrales obligatorios de AC-4 y AC-5. |
| AC-15 | Copiar ruta, Ctrl+C, menú contextual, ordenación, ruta completa al pasar el ratón, indicador cloud y persistencia de tamaño y posición de ventana. Interfaz limpia. | Prueba de interacción y reapertura en Windows. |
| AC-16 | `RoyoFind-v1.0.0-win64.zip` portable con `busca.exe` y `LEEME.txt` breve en español; fuentes versionadas, informe reproducible, matriz de 17 criterios, evidencia Windows y limitaciones. | Extraer y ejecutar en Windows limpio sin Rust instalado, sin administrador. |
| AC-17 | Recuperación controlada ante disco lleno, permisos insuficientes, índice corrupto, archivos desaparecidos y cambios masivos. Errores recuperables en español. | Simular fallos de forma aislada y verificar recuperación sin panic. |

## Restricciones

- Rust stable MSVC, un crate `royofind` y binario `busca` (`busca.exe`); Windows 10/11 x86_64; sin administrador.
- Implementar F0-F2 de `docs/PLAN.md`; no contradecir las decisiones técnicas zanjadas (mmap propio, ruta original WTF-8 vs plegada, walker Windows propio, watcher por resolución de estado, atomicidad).
- No modificar `.pi/engineering-team/config.json` durante la misión (política de verificación congelada en `team_start`).
- No incluir datos personales, rutas reales ni fixtures reales en el repositorio público; sin golden local versionado.
- Interfaz y mensajes en español; la GUI no muestra terminal ni configuración avanzada.
- No tocar el repositorio padre que contiene la carpeta del proyecto; cambios solo en RoyoFind.

## Fuera de alcance

- Búsqueda en contenido (Tantivy), extracción PDF/TXT/MD/DOCX, snippets y `busca --texto` (misión 2 / F3).
- OCR, búsqueda semántica, vectores e IA.
- USN Journal/MFT, índice de carpetas, unidades de red, binarios/comprimidos.
- Bandeja del sistema, autostart con Windows, servicios residentes, instalador firmado, configuración visual de raíces.
- Despliegue en VPS/Linux.

## Aclaraciones

- **Alcance de la misión** El MVP entrega búsqueda por nombre usable por el equipo sin consola; el contenido va en un issue posterior.
- **Formato del índice** mmap propio con escritura atómica y validación estricta; no DB embebida.
- **Raíces por defecto** perfil del usuario sin AppData + raíces extra de la config; la etiqueta de la GUI muestra `Todo (perfil y proyectos)` cuando hay raíz extra configurada y `Todo (perfil)` si no.
- **Benchmark** el gate de rendimiento se verifica con el corpus sintético versionado (`busca bench --sintetico`), sin datos personales; el golden real (37 PDF / 25 hits) es verificación manual del owner fuera del repo.
- **Verificación** los comandos automatizados son los de `.pi/engineering-team/config.json` ejecutados vía `scripts\verify.cmd`.
- **Procedencia contractual** consolida la issue #1 y el anexo #2 revisión 4 aprobada; AC-6 íntegro con pestañas Todo, PDF, Word y Texto enumeradas con comas.

## Evidencia de cierre (v1.0.0)

La matriz AC-1..AC-17 con la evidencia obtenida y las limitaciones conocidas está en
[`docs/qa-v1.md`](../qa-v1.md). El informe de rendimiento reproducible está en
[`docs/bench/v1.md`](../bench/v1.md).
