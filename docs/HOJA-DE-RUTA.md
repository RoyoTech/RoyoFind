# RoyoFind — Hoja de ruta progresiva (rev. 1, 2026-12-27)

**Principio de ordenación:** cada fase se gobierna por su Issue en GitHub, con formato **POI** (propósito, contexto, fundamentos, restricciones, resultados esperados) y criterios de aceptación verificables. La autonomía técnica del constructor (**DOI**) se ejerce dentro de ese ámbito y de [`AGENTS.md`](../AGENTS.md). **Ninguna fase modifica el comportamiento de Windows sin activación explícita y reversión demostrada (ACA).**

**Convención de prioridades:** P0 = valor inmediato y riesgo bajo sobre la base v1; P1 = salto arquitectónico con evidencia previa; P2 = ampliación del horizonte condicionada a demanda y reversibilidad.

---

## F0 — Gobernanza, principios y trazabilidad · **P0 · completada en esta revisión**

| Campo | Contenido |
|---|---|
| Propósito | Registrar la visión integral, el marco canónico y el inventario de reutilización; abrir los Issues que gobernarán el trabajo. |
| Restricciones | No tocar código de producto; no modificar `.pi/engineering-team/config.json`; conservar `scripts\verify.cmd` en verde. |
| Criterios de aceptación | [`VISION.md`](VISION.md), [`PRINCIPIOS.md`](PRINCIPIOS.md), [`AUDITORIA-WINRUST.md`](AUDITORIA-WINRUST.md), [`REUTILIZACION.md`](REUTILIZACION.md), [`HOJA-DE-RUTA.md`](HOJA-DE-RUTA.md) y ADRs presentes; `docs/PLAN.md` y `AGENTS.md` actualizados sin contradicción silenciosa; Issues creados; `scripts\verify.cmd` en verde. |
| Reversión | Documentación y Issues: reversión por git / cierre de Issues. |

## F1 — Contenido documental multiformato, aislado y sin falsos negativos · **P0**

| Campo | Contenido |
|---|---|
| Propósito | Cumplir `--texto` y la pestaña de contenido con PDF, TXT/MD, DOCX, XLSX, PPTX y Office legado, snippets con mayúsculas originales y sync incremental fiable. |
| Fundamentos | Reutilización directa validada de `common/src/extract.rs` + `extract/worksheet.rs` ([`AUDITORIA-WINRUST.md`](AUDITORIA-WINRUST.md) §5.2) tras adapter ACA; proceso hijo con timeout; `content.manifest` con `FileIdInfo` + `ChangeTime` + USN por archivo. |
| Restricciones | Sin admin, sin red; `FILE_FLAG_OPEN_NO_RECALL`; nunca hidratar placeholders; presupuesto de contenido ≤ 2 GB configurable; **distinguir «sin texto», «ilegible» y «error de extracción»**. |
| Resultados esperados / AC | 1) Golden local de 25 hits de contenido y golden de 37 PDF por nombre sin regresión. 2) Corpus sintético multiformato con `PL0001` en UTF-8/UTF-16/CP1251/DOCX/XLSX/PPTX/PDF: 100 % de hits, fórmulas XLSX ruidosas excluidas. 3) Documentos corruptos: proceso hijo termina en < 20 s, padre estable, estado «ilegible» reintenta, nunca falso «sin texto» silencioso. 4) Edición in-place conservando mtime y tamaño detectada. 5) `--texto` en caliente < 1 s sobre el corpus golden; snippets legibles con caso original. 6) `cargo fmt/clippy/test` en verde. |
| Reversión | Módulo `content/` y `royofind-extract` desactivables; borrar `content/` + `content.manifest` regenera sin tocar `names.idx`. |

## F2 — Rendimiento del núcleo: consultas amplias, términos redundantes y arranque · **P0**

| Campo | Contenido |
|---|---|
| Propósito | Eliminar los cuellos medidos frente a WinRust sin perder integridad ni corrección Unicode. |
| Fundamentos | Query amplia `file` sobre 1,5 M: RoyoFind 141,5 ms vs WinRust 69,2 ms (`AUDITORIA-WINRUST.md` §5.1); `needed()` de `search.rs:104`; arranque CLI p95 127,3 ms. |
| Restricciones | Conservar CRC y validación estructural completa, WTF-8 + plegado NFKD, ranking determinista y presupuesto ≤ 200 MB / 520k. |
| Resultados esperados / AC | 1) Query amplia sobre 1,5 M < 60 ms en el mismo arnés reproducible. 2) Consulta patológica (`a a a ... ×2000`) < 50 ms. 3) Motor p95 sobre 500k ≤ 6,5 ms y CLI p95 ≤ 110 ms sin daemon. 4) 0 regresiones en `cargo test` y golden de nombres. |
| Reversión | Cambios acotados a `src/query.rs` y `src/search.rs`; sin cambio de formato de índice. |

## F3 — Motor residente de usuario y comunicación entre componentes · **P1**

| Campo | Contenido |
|---|---|
| Propósito | Reducir el tiempo de arranque de la CLI y ofrecer un canal estable para launcher/GUI sin elevación. |
| Fundamentos | `main.rs::serve`, `watch.rs::Watch`, `common/src/search/mod.rs` adaptados a perfil de usuario; sin SYSTEM, sin tareas programadas, sin creación de journal. |
| Restricciones | Ningún servicio de Windows ni tarea SYSTEM; pipe con SDDL del usuario actual, `PIPE_REJECT_REMOTE_CLIENTS`, `SECURITY_IDENTIFICATION`, watchdog; modo `--sin-servicio` siempre disponible. |
| Resultados esperados / AC | 1) CLI con daemon activo p95 ≤ 25 ms (medido con `busca bench` en igualdad de condiciones). 2) Cliente no autorizado rechazado; cliente silencioso desconectado por watchdog < 15 s. 3) Sin daemon, comportamiento idéntico a v1. 4) Cierre limpio y liberación del pipe sin dejar procesos. |
| Reversión | Desactivación del daemon por flag/config; `busca` sigue funcionando en modo proceso único. |

## F4 — Lanzador rápido, catálogo de apps y atajos globales · **P1**

| Campo | Contenido |
|---|---|
| Propósito | Encontrar y lanzar aplicaciones (incluidas MSIX/Store sin `.lnk`) y documentos recientes, con atajos globales configurables. |
| Fundamentos | `common/src/apps/*`, `common/src/usage.rs`, `common/src/launch/lnk.rs`, `common/src/shortcuts/*` tras adapter ACA (contratos propios, sin `crate::t!`). |
| Restricciones | Sin reemplazar el Menú de Inicio ni la barra de Windows; todo opt-in; apertura solo por API de Windows sobre ruta validada; atajos registrados en registro de cambios reversible. |
| Resultados esperados / AC | 1) Apps Store/AppsFolder localizables por nombre y iniciales (`vsc`, `calc`) en corpus sintético de prueba. 2) Registro de atajos configurable, detección de conflictos, `none` desactiva, broadcast de recarga. 3) Desinstalar/restaurar devuelve el estado previo de cada atajo registrado y se verifica con test. 4) Ningún atajo por defecto secuestra `Win`, `Alt+Tab` ni combinaciones del sistema. |
| Reversión | Journal de atajos en `%LOCALAPPDATA%\RoyoFind`; `busca oficial --desinstalar-atajos` restaura valores previos. |

## F5 — Frescura eficiente y formato de índice compacto (v2) · **P1/P2**

| Campo | Contenido |
|---|---|
| Propósito | Reducir tamaño, RAM y tiempo de arranque del índice, y acelerar la reconciliación tras overflow sin exigir admin. |
| Fundamentos | USN *unprivileged* de `plugins/rust-explorer/src/finding/sizes/smart/journal.rs:59`; densidad de `index.rs` (37 B/entrada) como referencia, **no** como sustitución ciega. |
| Restricciones | Conservar CRC, atomicidad, WTF-8 exacto y plegado NFKD; bump de versión y migración automática; **nunca** crear/redimensionar USN journal ni pedir elevación; fallback completo al walker actual. |
| Resultados esperados / AC | 1) Índice ≤ 80 MB para 1,5 M registros sintéticos y apertura+validación < 50 ms (frente a 155 MB / 84,9 ms). 2) Detección de cambios offline mediante USN unprivileged con `UsnJournalID` y salto ≤ 16 MiB; si el journal no existe o se desborda, reconciliación completa sin error. 3) Tests de corrupción y migración v1→v2 en verde. |
| Reversión | `names.idx` v1 conservado como backup hasta validar v2; regeneración desde cero siempre disponible. |

## F6 — Capacidades de productividad opt-in (evaluadas una a una) · **P2**

Cada capacidad abre **su propio Issue POI** y no se inicia sin evidencia de demanda y diseño de reversión:

1. **Análisis de almacenamiento (solo lectura):** reutilización de `common/src/mft*.rs` y `plugins/rs-du`; modo `$MFT` con admin **explícito y opcional**, fallback sin admin; nunca borra sin confirmación.
2. **Monitorización de procesos (solo lectura):** `sysinfo` + Win32; sin IFEO ni sustitución de `taskmgr.exe` por defecto.
3. **Explorador de archivos, barra, Menú de Inicio:** Decisión ADR específica; convivencia con Windows por defecto, activación independiente, reversión verificada antes de tocar registro o shell.
4. **Personalización y temas:** tomar solo datos de paleta/tema si se preserva la identidad visual de RoyoFind; sin adoptar `style/*` + `dwrite/*` + `rust-glass` como bloque.

## Transversal — Evaluación competitiva reproducible

`docs/bench/` guardará únicamente métricas agregadas y procedimientos (invariante 8). La comparación con WinRust y otras alternativas se hará **en igualdad de condiciones** (mismo corpus sintético, misma consulta, mismo equipo, mismo perfil de compilación), distinguiendo cifras **medidas** de **estimaciones** y registrando fecha, SHA del binario y comando exacto. Referencia inicial: [`AUDITORIA-WINRUST.md`](AUDITORIA-WINRUST.md) §5.
