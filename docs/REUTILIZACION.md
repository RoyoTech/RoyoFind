# Registro de procedencia, licencias y atribuciones

Libro de registro de todo código, algoritmo o componente reutilizado en RoyoFind. **Se mantiene por PR**: cada incorporación añade fila con archivo de origen, licencia, copyright, adaptaciones y verificación. Ningún archivo de WinRust se copia al repo sin completar este registro y conservar el aviso de licencia correspondiente.

## Política

- **Licencias aceptadas:** MIT, Apache-2.0, Zlib o equivalentes permisivas, con avisos y atribución conservados.
- **Aislamiento ACA:** el código reutilizado entra detrás de un adapter propio; el núcleo `royofind-core` no depende estructuralmente de `winrust-common`. El adapter es sustituible sin tocar el contrato.
- **No entrenamiento:** se respeta el aviso `ANTHROPIC-AI-TRAINING-REFUSAL.md` de WinRust en lo relativo a no incluir sus materiales en datasets de entrenamiento; la reutilización de código se realiza bajo la autorización expresa del owner y las licencias del proyecto.
- **Verificación:** cada reutilización debe acompañarse de tests propios que cubran el contrato adaptado, no solo los tests del proyecto de origen.

## Pendiente de incorporación (planificado, no presente aún en el código)

| ID | Componente RoyoFind | Origen (Commit `73cb6e7`) | Licencia / Copyright | Adaptación prevista | Estado |
|---|---|---|---|---|---|
| R-01 | `royofind-extract` | `common/src/extract.rs`, `common/src/extract/worksheet.rs` | MIT OR Apache-2.0 / © 2026 Lemxy | Conservar texto original para snippets; `serve_filter()` en proceso hijo; distinguir sin texto / ilegible / error; fallback PDF | Validado en prototipo `%TEMP%`; **no incorporado** |
| R-02 | `content::stamp`, `content::cache` | `common/src/content/stamp.rs`, `cache.rs` | MIT OR Apache-2.0 / © 2026 Lemxy | Integrar como invalidation robusta y pre-filtro auxiliar de `content.manifest` | Estudiado; **no incorporado** |
| R-03 | `content::grep` progresivo | `common/src/content/mod.rs` | MIT OR Apache-2.0 / © 2026 Lemxy | Cancelación por `search_seq` y publicación de prefijo ordenado en GUI; sin SERVICE SYSTEM | Estudiado; **no incorporado** |
| R-04 | `storage::mft` | `common/src/mft.rs`, `mft_read.rs`, `mft_runs.rs`, `mft_walk.rs` | MIT OR Apache-2.0 / © 2026 Lemxy | Módulo opt-in; modo $MFT solo con elevación explícita; fallback sin admin | Evaluado; **no incorporado** |
| R-05 | `launcher::apps` | `common/src/apps/*`, `startmenu.rs`, `usage.rs`, `launch/lnk.rs` | MIT OR Apache-2.0 / © 2026 Lemxy | Separar lógica pura del COM; rutas/config de RoyoFind; plegado NFKD | Evaluado; **no incorporado** |
| R-06 | `hotkeys` | `common/src/shortcuts/*` | MIT OR Apache-2.0 / © 2026 Lemxy | Quitar `crate::t!`; store en `%APPDATA%\RoyoFind`; journal de reversión | Evaluado; **no incorporado** |
| R-07 | `integration::journal` | `common/src/journal.rs` | MIT OR Apache-2.0 / © 2026 Lemxy | Almacén de usuario sin HKLM por defecto; reproducción inversa verificada por test | Evaluado; **no incorporado** |
| R-08 | `search::rules` | `common/src/search/rules.rs` | MIT OR Apache-2.0 / © 2026 Lemxy | Filtrado de exclusiones en consulta, sin cambiar poda en origen | Evaluado; **no incorporado** |
| R-09 | `ipc` (patrón) | `plugins/rust-search/src/main.rs`, `watch.rs`, `common/src/search/mod.rs` | MIT OR Apache-2.0 / © 2026 Lemxy | Reimplementación con SDDL de usuario, sin SYSTEM ni tareas | Estudiado; **no incorporado** |
| R-10 | `watch::usn_unprivileged` (patrón) | `plugins/rust-explorer/src/finding/sizes/smart/journal.rs` | MIT OR Apache-2.0 / © 2026 Lemxy | Acelerador opcional con `continuous()` y fallback al walker | Estudiado; **no incorporado** |

## Dependencias de terceros ya presentes en RoyoFind v1.0.0

Todas declaradas en `Cargo.toml` / `Cargo.lock` con sus versiones y checksums; ninguna requiere atribución adicional más allá del manifiesto de Cargo: `chrono`, `crc32fast`, `eframe`/`egui`, `memchr`, `memmap2`, `notify`, `nucleo-matcher`, `rayon`, `serde`, `serde_json`, `tempfile`, `toml`, `unicode-normalization`, `windows-sys`.

## Licencia propia de RoyoFind

**Pendiente de decisión del owner:** el repo público no declara hoy archivo `LICENSE`. Antes de la primera incorporación de código reutilizado (R-01), RoyoFind debe declarar licencia compatible y añadir los avisos `LICENSE-MIT` / `LICENSE-APACHE` o el que se decida, en cumplimiento de las obligaciones de atribución.
