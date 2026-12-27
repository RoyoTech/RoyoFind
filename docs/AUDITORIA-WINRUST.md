# Auditoría técnica de WinRust y mapa de reutilización para RoyoFind

**Fecha:** 2026-12-27 · **Fuente auditada:** `https://github.com/HuhDept/WinRust`, commit `73cb6e783443ab657b5b7c06c7522706a1bf5e4f` (2.298+ commits, 17k stars).  
**Método:** lectura del código fuente real, compilación de `plugins/rust-search` y `common` en el toolchain de RoyoFind (`rustc 1.97.1 x86_64-pc-windows-msvc`), benchmarks sintéticos en igualdad de condiciones y prototipo de reutilización directa en `%TEMP%`. **No se instaló WinRust ni se modificaron servicios de Windows.**  
**Visión aplicada:** [`VISION.md`](VISION.md) y marco [`PRINCIPIOS.md`](PRINCIPIOS.md) (II / POI / DOI / ACA).

---

## 1. Inventario real del producto

WinRust no es un buscador: es un **replace-shell completo** empaquetado en un único instalador `plugin-launcher.exe` con manifiesto de elevación, `payload.txt` y `build.rs` que incrusta los binarios de cada plugin.

| Componente | Archivos clave | Función | Acoplamiento a Windows |
|---|---|---|---|
| `src/` (installer) | `main.rs::PLUGINS`, `src/install/*`, `src/update/*` (1.696 líneas) | Tabla de plugins, instalación/desinstalación, journal de cambios, actualización firmada ed25519 + swap por etapas | **Alto**: admin, HKLM, servicios, tareas SYSTEM, IFEO |
| `common/` | `mft*.rs`, `extract.rs`, `content/*`, `search/*`, `apps/*`, `shortcuts/*`, `launch/*`, `style/*`, `dwrite/*`, `journal.rs`, `i18n.rs` | Biblioteca compartida: lectura NTFS/MFT, extracción, búsqueda, catálogo de apps, atajos, temas, 15 idiomas | Mixto: mucho código puro y autocontenido + capas Win32 acopladas |
| `plugins/rust-search` | `ntfs.rs`, `index.rs`, `search.rs`, `links.rs`, `refs/*`, `main.rs`, `watch.rs`, `bin/rs-launcher/` | Buscador NTFS/ReFS con `--serve`, USN Journal, pipe por unidad y tarjeta de búsqueda Alt+Space | **Alto** si se usa `--serve` con SYSTEM; **bajo** en `index.rs`, `search.rs`, `content/*`, `extract.rs` |
| `plugins/topbar`, `ReShell` | `plugins/topbar/src/*`, `common/src/style/*`, `vendor/rust-glass` | Barra de tareas, 13 estilos, Liquid Glass (wgpu/winit), menús, tray | **Muy alto**: sustituye Explorer |
| `plugins/rust-explorer` | `listing/*`, `finding/*`, `zip` / `sevenz-rust2` | Explorador con pestañas, escritorio, compresión ZIP/7z, búsqueda de tamaños con USN unprivileged | **Muy alto** como shell; **bajo/medio** en algoritmos de listado y tamaños |
| `plugins/wiztree`, `rs-du` | `common/src/mft.rs`, `mft_read.rs`, `mft_walk.rs`, `mft_runs.rs` | Mapa de uso de disco y du rápido leyendo `$MFT` con fallback de directorio | Medio: `\\.\C:` para $MFT (admin), fallback sin admin |
| `plugins/rtaskmgr-win32` | `native-windows-gui`, `sysinfo`, `winapi` | Administrador de tareas, gráficos CPU/RAM/disco/GPU | Medio: IFEO para sustituir `taskmgr.exe` |
| `plugins/wintools`, `rust-settings`, `rust-shortcuts`, `rusty-lyrics`, `photoview`, `rs-wallpaper`, `oxid-settings`, `view-bar-spotify`, `debloat`, `purge` | `plugins/<name>/src/*` | Utilidades, ajustes, atajos, letras, visor de fotos, fondo, widget Spotify, debloat y purge | De nulo (utilidades) a **irreversible** (`purge`) |

### Mecanismos de integración y reversión

- **Journal de cambios** ([`common/src/journal.rs`](https://github.com/HuhDept/WinRust/blob/main/common/src/journal.rs), `src/install/journal.rs`): cada modificación de registro/servicio escribe la línea `reg|clave|valor|tipo|dato` o `svc|nombre|modo` **antes** de aplicar el cambio; la desinstalación reproduce en orden inverso. Guardado en `Program Files` (solo admin) para evitar que un usuario siembre una reversión maliciosa. **Patrón de alta calidad, directamente adaptable sin elevación** para los módulos opt-in de RoyoFind.
- **Clasificación de plugins** (`src/main.rs::SHELL / REPLACE / APPS / CLEANUP`): advierte explícitamente antes de desactivar WSearch, SearchHost, Explorer o servicios. `plugin-launcher install ... --dry-run --json` previsualiza orden y avisos.
- **Actualización firmada** (`src/update/manifest.rs`, `swap.rs`, `stage2.rs`, `update-key.pub`, `tools/winrust-sign`): manifiesto ed25519 + SHA-256, swap por etapas y rollback. RoyoFind hoy no tiene auto-actualizador; es un patrón a estudiar si se publican módulos integrados.
- **Aislamiento de privilegios en contenido** (`common/src/content/mod.rs:1-3`): el servicio SYSTEM **solo devuelve rutas candidatas**; el cliente de usuario lee los archivos con sus propios derechos y lanza el parser en un hijo. Excelente separación, aunque RoyoFind no necesita SERVICE SYSTEM.

---

## 2. Dependencias y licencias

WinRust y `vendor/rust-glass` declaran **MIT OR Apache-2.0** (`LICENSE-MIT`: Copyright 2026 Lemxy; `LICENSE-APACHE`). Dependencias de interés para RoyoFind:

| Crate | Versión | Uso en WinRust | Licencia | Apta para reutilización |
|---|---|---|---|---|
| `miniz_oxide` | 0.9 | Inflate con límite en OOXML (`extract.rs:177`) | MIT / Zlib / Apache-2.0 | ✅ |
| `quick-xml` | 0.41 | Celdas `inlineStr` sin fórmulas (`extract/worksheet.rs`) | MIT | ✅ |
| `zip` | 9.8 | Tests y compresión en `rust-explorer` | MIT / Apache-2.0 | ✅ |
| `windows-sys` / `windows` | 0.61 / 0.62 | APIs nativas | MIT / Apache-2.0 | ✅ (ya usada por RoyoFind) |
| `sysinfo` | 0.40 | Métricas de `rtaskmgr-win32` | MIT | ✅ (para módulo procesos) |
| `sevenz-rust2` | 0.25 | ZIP/7z en `rust-explorer` | MIT / Apache-2.0 | ⚠️ solo si se hace explorador |
| `native-windows-gui` | 1.0 | GUI Win32 clásica de `rtaskmgr-win32` | MIT | ⚠️ acopla UI a Win32, evita en núcleo |
| `rhai` | 1.27 | Mods del lanzador | MIT | ❌ fuera del horizonte |
| `ed25519-dalek`, `sha2` | 3.0 / 0.10 | Manifiestos firmados | MIT / Apache-2.0 | ⚠️ solo con auto-updater |

**Aviso del autor:** [`ANTHROPIC-AI-TRAINING-REFUSAL.md`](https://github.com/HuhDept/WinRust/blob/main/ANTHROPIC-AI-TRAINING-REFUSAL.md) rechaza el uso de material de WinRust por Anthropic y terceros para entrenar, afinar, evaluar o mejorar modelos. Bajo la autorización expresa del owner ([`VISION.md`](VISION.md) §5) esta auditoría y la reutilización de código se limitan a análisis técnico y componentes bajo licencias permisivas con atribución; **ningún material se añade a datasets de entrenamiento**. Si en el futuro el owner quiere eliminar la dependencia de código de WinRust, la política ACA permite sustituir el adapter por una implementación propia sin tocar el núcleo.

---

## 3. Matriz de reutilización (criterio ACA)

| Capacidad RoyoFind | Origen WinRust | Veredicto ACA | Justificación y límites |
|---|---|---|---|
| Extracción TXT/UTF-16/ANSI/CP1251, DOCX/XLSX/PPTX, PDF/Office legado | `common/src/extract.rs`, `extract/worksheet.rs` | **REUTILIZAR DIRECTAMENTE (adapter)** | 420 líneas, autocontenido, licencia MIT/Apache, probado empíricamente (§5). Adaptar `text()` para conservar mayúsculas y devolver estado explícito; conservar `serve_filter()` para aislamiento de proceso. |
| Caché bloom 3-gramas + stamp de invalidación | `common/src/content/cache.rs`, `stamp.rs` | **REUTILIZAR / ADAPTAR** | Pre-filtro de bajo coste y detección de cambios con `FileIdInfo`+`ChangeTime`+USN por archivo; integrar como capa auxiliar del `content.manifest` de Tantivy, no como sustituto del índice invertido. |
| Búsqueda y exclusión de contenido con streaming progresivo | `common/src/content/mod.rs` | **ADAPTAR** | `grep` por lotes con orden estable, cancelación por `QUERY_SEQ` y publicación de prefijo ordenado; útil para UI en vivo. No incorporar `ask()` con SYSTEM: RoyoFind lee con derechos del usuario. |
| Análisis de almacenamiento (MFT) | `common/src/mft.rs`, `mft_read.rs`, `mft_runs.rs`, `mft_walk.rs` | **REUTILIZAR DIRECTAMENTE (módulo opcional)** | ~1.600 líneas, malos records y fixups validados, `walk_threads` según seek penalty, fallback sin admin para ReFS/FAT. Requiere admin **solo** para $MFT crudo; el fallback `scan_tree` funciona sin elevación. |
| Catálogo de apps y lanzamiento (AppsFolder / Store) | `common/src/apps/*`, `common/src/startmenu.rs`, `common/src/usage.rs`, `common/src/launch/lnk.rs` | **REUTILIZAR / ADAPTAR** | Resuelve una laguna real de RoyoFind: apps MSIX sin archivo `.lnk` no aparecen por nombre. Separar la lógica pura de catalogación/ranking del COM de `windows` tras un trait. |
| Atajos globales configurables | `common/src/shortcuts/*` | **REUTILIZAR / ADAPTAR** | `RegisterHotKey`, store en `%APPDATA%`, broadcast de recarga, detección de conflictos. Quitar dependencia de `crate::t!` y rutas `WinRust\`. |
| Registro reversible de cambios | `common/src/journal.rs`, `src/install/journal.rs` | **ADAPTAR** | Ideal para opt-in de integración con Windows; almacenar journal en `%LOCALAPPDATA%\RoyoFind` con permisos de usuario, nunca HKLM por defecto. |
| Exclusiones por componentes | `common/src/search/rules.rs` | **ADAPTAR** | `Exclude::hides`, `hidden` sin alloc para ASCII y `lower_eq` con caso griego; útil para filtrado a la carta en consulta. |
| USN Journal en caliente | `plugins/rust-search/src/ntfs.rs`, `links.rs` | **ESTUDIAR / SOLO FRAGMENTO** | El motor completo exige admin y crea journal de 32 MiB ⇒ incompatible con el núcleo. **Sí** reutilizar el patrón unprivileged de `plugins/rust-explorer/src/finding/sizes/smart/journal.rs::advance` como acelerador opcional con fallback. |
| Índice en memoria + snapshot | `plugins/rust-search/src/index.rs`, `index/snapshot.rs` | **ESTUDIAR (no sustituir)** | Densidad superior (37 B/entrada vs 108–250 B), pero sin CRC y sin plegado NFKD. Inspira el formato v2 de RoyoFind, no reemplaza `names.idx` sin evidencia y bump de versión. |
| Pipe y watchdog de servicio | `main.rs::serve`, `watch.rs::Watch`, `common/src/search/mod.rs` | **ADAPTAR** | SDDL de usuario, `PIPE_REJECT_REMOTE_CLIENTS`, `SECURITY_IDENTIFICATION`, `CancelSynchronousIo`; sin SYSTEM ni tareas programadas. |
| Shell, topbar, installer, mods, 15 idiomas, GUI Win32/Direct2D | `plugins/topbar`, `rust-explorer` (shell), `rs-launcher`, `src/install/*` | **DESCARTAR COMO BLOQUE** | Contrarios a la identidad de RoyoFind y a sus invariantes 7 y 9. Solo tomar ideas aisladas (ranking `path_tier`, `needed()`, bloqueo por seek penalty) e implementarlas con contrato propio. |

---

## 4. Fortalezas y limitaciones de WinRust frente a la nueva visión

**Supera a RoyoFind hoy en:** densidad de índice y coste de arranque (53 MB / 51 ms vs 155 MB / 692 ms en 1,5 M), frescura USN sin rescan, extracción documental multi-formato ya resuelta, aislamiento de procesos con timeout, invalidación resistente a mtime conservado, IPC con watchdog, catálogo de apps Store, atajos configurables y análisis de disco por MFT.

**Limitaciones que RoyoFind puede superar:**

- **Corrección Unicode:** `to_lowercase()` sin NFKD y `String::from_utf16_lossy` (pierde acentos/ñ y surrogates); RoyoFind ya tiene plegado NFKD + WTF-8 roundtrip exacto.
- **Integridad del índice:** snapshot `RSIDX002` sin checksum y publicación sin `sync_all`/reintentos; RoyoFind ya valida CRC de cabecera+cuerpo y publica atómicamente.
- **Privacidad y alcance:** índice SYSTEM de **todos los archivos de todas las cuentas** del volumen, con exclusiones aplicadas solo al consultar; RoyoFind excluye en origen y no requiere elevación.
- **Arranque y consumo:** el servicio reside permanentemente por unidad; RoyoFind puede ofrecer daemon opcional de usuario sin tareas SYSTEM.
- **Extracción sin caso original y dependencia de IFilter:** `extract::text` devuelve minúsculas y el PDF depende de `Windows.Data.Pdf.dll`/IFilter del sistema; RoyoFind debe añadir fallback y conservar texto original para snippets.
- **Acoplamiento masivo:** un workspace de ~20 plugins y un instalador que modifica WSearch/Explorer/Servicios; ACA exige capacidades independientes y reversibles, no un bloque monolítico.

---

## 5. Evidencia empírica (mismo equipo, sin datos personales)

### 5.1 Comparativa de motor e índice (1.499.999 nombres sintéticos `Some_File_Name_{i}.dat`, consulta `name_77`, 11.111 hits)

| Métrica | WinRust (`rs` tests `--ignored`) | RoyoFind (arnés sobre `src/` real) |
|---|---|---|
| Tamaño del índice | **53 MB** (37 B/entrada) | 155 MB (108 B/reg con `C:\a\`) |
| Escritura snapshot | **51,2 ms** | 691,5 ms |
| Apertura + validación | 33,7 ms (sin CRC) | 84,9 ms (CRC + validación estructural) |
| Query selectiva | 29,3 ms fría / 15,3 ms caliente | **8,28 ms** mediana |
| Query amplia `file` (1,5 M hits) | **69,2 ms** | 141,5 ms (mejorable con top-K acotado) |

Bench oficial RoyoFind sin contención (500.000 registros): motor p50 **3,402 ms** / p95 **6,311 ms**; CLI p50 **125,484 ms** / p95 **127,293 ms**; índice 90,38 MB; RSS 100,45 MiB.

### 5.2 Prototipo de reutilización directa de `winrust-common::extract::text`

Arnés temporal en `%TEMP%` compilado con Rust 1.97.1 / edition 2021 consumiendo `common` (edition 2024) sin modificar WinRust; `serve_filter()` habilita el aislamiento en proceso hijo:

| Archivo sintético | Tiempo | Resultado | `PL0001` |
|---|---|---|---|
| `utf8.txt`, `utf16.txt`, `cp1251.txt` | 7,5 / 6,5 / 4,1 ms | Texto normalizado a minúsculas | ✅ |
| `a.docx` (palabra partida en dos `<w:t>`) | 0,2 ms | `"informe pl0001 \n"` | ✅ |
| `b.xlsx` (sharedStrings + `inlineStr` + fórmula `SUM`) | 6,7 ms | `"compartidopl0001\nenlineapl0001\n"` (fórmula excluida) | ✅ |
| `c.pptx` | 5,4 ms | `"diapositiva pl0001"` | ✅ |
| `simple.pdf` (IFilter vía `Windows.Data.Pdf.dll`) | 95,0 ms | `"informe pl0001 "` | ✅ |
| `corrupt.docx`, `corrupt.pdf` | 6,8 / 53,5 ms | `None` ⇒ **ilegible/reintenta**, sin crash | — |

**Conclusión:** la reutilización directa es viable en el toolchain de RoyoFind con 5 crates adicionales permisivos, cubre los formatos del horizonte y aísla fallos sin código adicional. Requiere un adapter para (a) preservar mayúsculas para snippets, (b) distinguir «sin texto» de «error», (c) fallback PDF si IFilter no está disponible y (d) no propagar el separator NUL del fallback CP1251 a la UI.

---

## 6. Riesgos y salvaguardas

| Riesgo | Salvaguarda |
|---|---|
| Acoplar `winrust-common` al núcleo | Aislar en `royofind-extract` / adapters; contratos propios; núcleo sin dependencia de WinRust |
| IFilter bloqueado o ausente en ediciones de Windows | Timeout 20 s, hijo aislado, fallback `pdf-extract`/`lopdf`, estado «no disponible» visible y nunca falso negativo silencioso |
| Elevación inadvertida por reutilizar `ntfs.rs` | USN de volumen queda fuera del núcleo; solo `FSCTL_READ_UNPRIVILEGED_USN_JOURNAL` opt-in con fallback |
| Pérdida de reversibilidad al integrar con Windows | Journal propio pre-change + `--desinstalar` verificado por tests antes de cada integración |
| Deriva de licencias / atribuciones | [`REUTILIZACION.md`](REUTILIZACION.md) como libro de registro, verificado en CI de documentación y PR |
