# RoyoFind — Plan de construcción (rev. 4)

**Fecha:** 2026-12-22 (rev. 3) · 2026-12-27 (rev. 4)  
**Estado:** plan de arquitectura y verificación del núcleo v1.0.0; **el horizonte estratégico vigente está en [`VISION.md`](VISION.md)**, la secuencia de trabajo en [`HOJA-DE-RUTA.md`](HOJA-DE-RUTA.md) y el marco rector en [`PRINCIPIOS.md`](PRINCIPIOS.md). La auditoría que motiva la revisión está en [`AUDITORIA-WINRUST.md`](AUDITORIA-WINRUST.md).  
**Carril:** I1 (reversible; el índice se borra y regenera).  
**Repositorio:** `https://github.com/RoyoTech/RoyoFind` (público).

> **Nota de continuidad (rev. 4):** las decisiones 1–9 de la §3 y las invariantes de `AGENTS.md` siguen vigentes para el núcleo. Las decisiones 10–11 y el alcance F3/F4 se revisan según la nueva visión integral, con trazabilidad en [`docs/adr/`](adr/) y en los Issues de la hoja de ruta. Ninguna revisión contradice en silencio este plan: los cambios se registran aquí y en los ADR.

---

## 1. Resumen y objetivo

RoyoFind es un buscador de archivos nativo para Windows escrito en Rust. Debe permitir que cualquier persona del equipo, sin conocimientos técnicos, abra una ventana, escriba un nombre y abra el archivo o su carpeta en segundos. La CLI existe para diagnóstico, automatización y scripts.

**Objetivo v1:**

- `busca <consulta>` responde en decenas de milisegundos sobre ~500.000 archivos indexados.
- `busca --texto <consulta>` encuentra palabras dentro de PDF, TXT, Markdown y DOCX con fragmento de contexto (fase posterior a la misión 1).
- Sin Windows Search, sin red, sin administrador, sin telemetría.

**No-objetivos v1:**

- Reemplazo total de Windows Search.
- OCR de PDF escaneados.
- Búsqueda semántica/vectores.
- Indexar contenido de binarios, archivos comprimidos o unidades de red.
- MFT/USN Journal en crudo, GUI avanzada, instalador firmado **en el núcleo v1** (revisado en rev. 4: USN *unprivileged* y MFT de solo lectura pasan a capacidades opt-in F5/F6 con evidencia y sin elevación por defecto; ver [`HOJA-DE-RUTA.md`](HOJA-DE-RUTA.md)).
- Despliegue en VPS Linux: el runtime real es un PC Windows; `busca.exe` es un binario MSVC y se prueba contra `C:` real.

---

## 2. Estado verificado de partida

Medido el 2026-12-22 sobre el equipo de desarrollo (Windows 11 x86_64, 16 CPU lógicas, 16 GB RAM, ~25 GB libres en `C:`):

| Comprobación | Resultado |
|---|---|
| Toolchain | Rust 1.97.1 `x86_64-pc-windows-msvc`, VS 2022 BuildTools 14.44, Windows SDK 10.0.26100. Hello-world MSVC compilado y ejecutado |
| Nota de PATH | En Git Bash `rustc` no está en `PATH` por defecto; hay que anteponer `%USERPROFILE%\.cargo\bin`. `scripts\verify.cmd` lo hace |
| Alcance de ejemplo | Perfil sin AppData ~360k archivos + raíz de proyectos podada ~162k; Dropbox ~17k está dentro del perfil; total ~520k. Con AppData serían ~1,25M ⇒ **AppData se excluye por defecto** |
| Golden de nombres | 37 PDF con `PL0001` en el nombre (case-insensitive) en el alcance de ejemplo; verificado con oráculo `fd -i` |
| Golden de contenido | 25 coincidencias de `PL0001` dentro de PDF, verificadas contra oráculo `pdftotext` + `rg` |
| Disco | 25 GB libres es un límite real: índice de nombres ≤ 200 MB; índice de contenido ≤ 2 GB configurable; limpiar `target/` al cerrar |
| Revisiones | Rev. 1 revisada por GLM-5.3-flash (otro linaje, solo lectura); hallazgos válidos incorporados en rev. 2 (atomicidad, ruta original vs plegado, watcher, upsert Tantivy, walker Windows). Rev. 3 añade GUI para usuarios básicos, mockup y arranque con Pi Engineering Team |

---

## 3. Decisiones técnicas zanjadas

1. **Índice de nombres:** binario **mmap propio**, no redb/SQLite/Tantivy.
   - Motivo: lectura pura sin locks ni arranque de BD, escaneo SIMD directo, reemplazo atómico y tamaño acotado.
   - Escritura atómica: `.tmp` → `sync_all` → rename con reintentos; se valida magic, versión, bounds y checksum al abrir; índice corrupto o versión desconocida ⇒ error claro y regenerar, nunca panic.
2. **Rutas originales vs plegadas:** dos capas separadas.
   - Se guarda la ruta original **byte a byte** en WTF-8 (`OsStr` de Windows) para mostrar y abrir, con roundtrip exacto incluso con nombres no UTF-8.
   - Se guarda una ruta plegada derivada solo para búsqueda: minúsculas Unicode + NFKD + eliminación de marcas combinantes (`Instalación` ≡ `instalacion`, `ñ` → `n`).
   - La consulta se pliega igual; NFC y NFD coinciden. `--exacto` desactiva el plegado.
3. **Dropbox/OneDrive online-only:** nombre y metadatos siempre; contenido nunca si el archivo es placeholder (`OFFLINE`, `RECALL_ON_OPEN`, `RECALL_ON_DATA_ACCESS`). Al abrir para leer contenido se usa `FILE_FLAG_OPEN_NO_RECALL`; no se descarga nada. `--descargar` no existe en v1.
4. **Junctions, symlinks y bucles:** no se siguen enlaces simbólicos, junctions ni mount points de directorio. Para directorios con `FILE_ATTRIBUTE_REPARSE_POINT` se consulta el tag: se atraviesan solo los Cloud Files (Dropbox/OneDrive); el resto se poda. Raíces normalizadas y sin anidar. Nada de `/mnt/c` ni duplicados WSL.
5. **Exclusiones:** por defecto fuera `AppData`, `.git`, `node_modules`, `target`, `vendor`, `.venv`, `.rustup`, `.cargo`, `.cache`, `.npm`, `.bun`, `$Recycle.Bin`, `System Volume Information`, `AppData\Local\Temp`, cachés de navegador y el propio directorio de índice. Incluidos: ocultos restantes, Descargas, Dropbox y raíces extra configuradas. Configurable en `%APPDATA%\RoyoFind\config.toml`.
6. **Walker:** walker propio con `windows-sys` (`FindFirstFileExW` + `FIND_FIRST_EX_LARGE_FETCH`, `WIN32_FIND_DATAW`) para obtener tamaño, `FILETIME` y atributos sin `stat` extra por archivo. Paralelismo con rayon; prefijo `\\?\` interno para rutas largas; errores de acceso denegado se cuentan y se muestran con `-v`.
7. **Búsqueda de nombres:** los términos posicionales deben aparecer todos en el **nombre base** (no en la ruta completa); `ruta:` busca en la ruta plegada. Frases entre comillas = subcadena contigua. Scan con `memchr::memmem`, paralelo por bloques si el volumen lo justifica; top-K con heap; ranking determinista (exacto > prefijo > límite de palabra > posición > longitud > mtime ↓ > ruta). Fuzzy con `nucleo-matcher` solo con `--difuso` o si el literal da 0 resultados.
8. **Filtros:** `ext:pdf,docx`, `-ext:tmp`, `tamano:>1mb`, `fecha:>2026-01-01`, `ruta:...`, frases, `--exacto`. Salida: tabla en TTY, rutas puras si no es TTY, `--json` con esquema estable, exit 0/1/2.
9. **Frescura:** `busca vigilar` hace reconciliación inicial completa y luego usa `notify` (ReadDirectoryChangesW) con debounce ~500 ms. Los eventos se acumulan como conjunto de rutas afectadas y, al cerrar cada ventana, se resuelve el estado real de cada ruta (upsert/remove): rename, duplicados y desorden convergen; rename de directorio dispara rescan del subárbol; overflow dispara reconciliación completa. Lock exclusivo de escritor; snapshot atómico.
10. **Contenido (fase 2, revisada en rev. 4):** Tantivy con `path` STRING indexado+stored, `body` TEXT y docstore comprimido para snippets con **caso original**; `content.manifest` con `FileIdInfo` + `ChangeTime` + USN por archivo (no solo path/mtime/size) y sync incremental por lotes. Extracción **en proceso hijo aislado con timeout** sobre un adapter de `winrust-common::extract` (TXT/UTF-8/UTF-16/ANSI/CP1251, DOCX/XLSX/PPTX, PDF/Office legado vía IFilter con fallback), registrado en [`REUTILIZACION.md`](REUTILIZACION.md); tres estados: texto / sin texto / ilegible-reintenta; nunca falso negativo silencioso. Sharing violations se tratan como transitorias, no como borrado. Ver ADR-0002 y F1 de la hoja de ruta.
11. **GUI:** `eframe`/`egui`, un solo binario; sin argumentos abre la ventana; con argumentos ejecuta la CLI. Especificación exacta en [`docs/UI.md`](UI.md) y mockup en [`docs/ui/mockup.png`](ui/mockup.png). En el MVP (misión 1) no se muestra el checkbox de búsqueda en contenido hasta que exista el motor F3.

---

## 4. Arquitectura

```
Perfil del usuario (sin AppData) + raíces extra configuradas
   │
   ├─ walker Windows (FindFirstFileExW + rayon, poda de exclusiones,
   │  sin seguir junctions/symlinks; Cloud Files se atraviesan)
   │        │
   │        ▼
   │  names.idx  (mmap inmutable, escritura atómica)
   │    ├─ rutas originales WTF-8
   │    ├─ rutas plegadas (minúsculas + sin acentos)
   │    └─ registros fijos ~48 B + tabla de extensiones
   │
   ├─ motor nombres: parser términos/filtros → scan memmem → ranking → top-K
   │
   ├─ frescura: notificar cambios → resolver estado real → snapshot atómico
   │
   ├─ GUI egui (búsqueda en vivo, abrir archivo/carpeta)  ← misión 1
   │
   └─ contenido Tantivy + extractores + content.manifest  ← misión 2
```

### 4.1 Formato de `names.idx`

- Cabecera: magic `ROYOFIND`, versión u32, generación u64, timestamp, nº registros, longitudes de secciones, raíces serializadas y checksum del cuerpo.
- Secciones: tabla de raíces, blob de rutas originales, blob de rutas plegadas, tabla de extensiones deduplicada, registros fijos ordenados por ruta plegada.
- Registro (~48 B): offsets y longitudes de ruta original y plegada, `name_rel` (inicio del nombre dentro de la ruta plegada), `ext_id`, flags (placeholder cloud, etc.), atributos, `mtime` i64, `size` u64.
- Validación estricta de bounds/versión/checksum al abrir.
- Sin trigramas en v1; si el motor supera 30 ms p95 con ~520k, se añade una sección opcional con bump de versión.

### 4.2 CLI

| Comando | Comportamiento |
|---|---|
| `busca.exe` (sin args) | Abre la GUI |
| `busca indexar` | Reconstruye/actualiza `names.idx` de forma atómica |
| `busca indexar --contenido` / `--todo` | Fase 2: sincroniza contenido / nombres + contenido |
| `busca <consulta>` | Búsqueda de nombres con filtros |
| `busca --texto <consulta>` | Fase 2: búsqueda en contenido con snippet |
| `busca vigilar` | Reconciliación inicial + watcher en primer plano |
| `busca estado` | Raíces, nº registros, generación, timestamp, tamaño, advertencias |
| `busca bench [--sintetico --registros N --json]` | Benchmark reproducible sin datos personales |

### 4.3 Rutas de datos y configuración

- Índice: `%LOCALAPPDATA%\RoyoFind\` (`names.idx`, `content/`, `content.manifest`, `lock`).
- Config: `%APPDATA%\RoyoFind\config.toml` (raíces, exclusiones, extensiones de contenido, tamaño máximo).
- Sin administrador. Sin red. Sin telemetría. Todo local.

---

## 5. Fases y puertas

| Fase | Construcción | Puerta medible |
|---|---|---|
| **F0 — Esqueleto** | Repo, crate `royofind`/`busca`, verificación automatizada, walker base | Compila release MSVC; `scripts\verify.cmd` en verde; baseline de walk anotado |
| **F1 — Motor de nombres + CLI** | `names.idx` mmap, parser, motor, filtros, fuzzy fallback, `--json`, `estado`, `bench` | p95 motor < 50 ms en caliente; CLI completo p95 < 150 ms; índice ≤ 200 MB para 500k; RSS < 200 MB; índice corrupto rechazado; tests WTF-8, rutas >260, junction, acentos, filtros, ranking; golden local 37/37 (verificación manual del owner, no en CI pública) |
| **F2 — Frescura + GUI mínima (MVP, issue #1)** | `vigilar`, debounce/resolución por ruta, lock, snapshot atómico; GUI egui según `docs/UI.md`; primer arranque con indexación automática | Crear/renombrar/borrar visible en ≤ 2 s sin rebuild; 100 eventos aleatorios convergen; crash/restart no corrompe; GUI usable sin consola: buscar, ver resultados, abrir archivo/carpeta, filtros, estado del índice; QA de todos los AC del issue #1 |
| **F3 — Contenido (F1 de la hoja de ruta)** | Adapter de extracción aislada multiformato, Tantivy, `content.manifest` robusto, snippets, `--texto`, sync incremental, placeholders | `--texto` reproduce el set de 25 hits del oráculo local con snippet y línea en < 1 s en caliente; 4 formatos Office/TXT + PDF; errores de extracción distinguibles de documentos sin texto; incremental solo reindexa cambiados; placeholders no se abren ni hidratan; QA de su issue |
| **F4 — Opcional / evolución integral** | USN *unprivileged*, índice v2, motor residente de usuario, launcher, atajos, almacenamiento, utilidades | Solo con necesidad demostrada, capacidades ACA independientes y reversión verificable; ver [`HOJA-DE-RUTA.md`](HOJA-DE-RUTA.md) F3–F6 |

**Corte de misión:** el issue #1 cubre F0–F2 (MVP usable por el equipo sin búsqueda en contenido). F3 se abre como issue posterior al aceptar el #1.

---

## 6. Verificación, tests y benchmark

- **Tests deterministas en repo** con corpus sintético (`tempfile`): roundtrip del índice, plegado Unicode (acentos, ñ, mayúsculas, NFC/NFD), parser de filtros, ranking, WTF-8/emoji/rutas >260, junction (`mklink /J` en test de integración), corrupción de cabecera, atomic rename/lock, watcher (timeouts amplios), sync incremental de contenido, snippets, share violation.
- **Golden local:** no se commitean rutas ni archivos personales. En la máquina del owner se compara contra `fd -i` (37 PDF) y `pdftotext` + `rg` (25 hits), y se cronometran indexación, consultas p50/p95, RSS y tamaño de índices. El repo solo guarda métricas agregadas (`docs/bench/`).
- **Benchmark sintético versionado:** `busca bench --sintetico --registros 500000 --json` crea un índice temporal con rutas ficticias y reporta p50/p95 de motor y CLI, RSS y tamaño; sirve para QA reproducible sin datos personales.
- **Puerta de calidad:** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`; en Windows se ejecutan vía `scripts\verify.cmd`. La política de verificación pertenece al propio proyecto y no se modifica durante la entrega.

---

## 7. Riesgos y mitigaciones

| Riesgo | Mitigación |
|---|---|
| PDFs defectuosos/panics (F3) | `catch_unwind` por archivo, tope de tamaño, fallback `pdftotext`, oráculo de 25 hits; PDF escaneado sin texto no se indexa (OCR fuera de v1) |
| AppData/cachés inflan índice y tiempo | Excluido por defecto (1,25M vs 0,52M); opt-in; presupuesto de tamaño y aviso en `estado` |
| Poco disco (25 GB) | Índice nombres ≤ 200 MB, contenido ≤ 2 GB configurable, docstore comprimido, `target/` limpio, aviso si libre < 5 GB |
| Watcher pierde/desordena eventos o rename de carpeta | Reconciliación inicial, resolución de estado real por ruta tras debounce, rescan de subárbol, rescan completo en overflow |
| Rename atómico bloqueado por lector mmap | Lectores con share-delete, retry con backoff, `.old` de recuperación |
| Hidratar archivos en la nube | Atributos + `FILE_FLAG_OPEN_NO_RECALL`; nombres siempre; nunca abrir placeholders |
| Rutas no Unicode / largas / permisos | WTF-8 roundtrip, `\\?\` en syscalls, skip con contador y `-v` |
| `rustc` fuera de PATH en Git Bash | `scripts\verify.cmd` antepone `%USERPROFILE%\.cargo\bin`; README lo documenta |
| Regresión de rendimiento | `busca bench --sintetico` y puerta p95 en AC-4 |

---

## 8. Privacidad y seguridad

- Todo local: índice en `%LOCALAPPDATA%`, config en `%APPDATA%`; sin red, sin telemetría, sin cuentas.
- El repo público no incluye rutas reales, nombres de usuario, archivos personales ni fixtures reales; solo datos sintéticos y métricas agregadas.
- Los tests crean su propio corpus temporal; nunca recorren el perfil real.
- La GUI no ejecuta comandos de shell a partir del texto de búsqueda; abrir archivo/carpeta usa la API de Windows con la ruta original.

---

## 9. Cierre de misión

- Cada entrega deja `scripts\verify.cmd` en verde (fmt, clippy, tests).
- `cargo build --release` produce `target\release\busca.exe`.
- Cambios solo dentro del repo `RoyoFind`; el repo padre de proyectos no se toca.
- Documentación actualizada (`README.md`, `docs/PLAN.md`, `docs/UI.md`) si cambia una decisión.
- Handoff de cierre con SHA, resultados de QA, riesgos residuales y estado de issues.

---

## 10. Revisiones

- **Rev. 0 (owner):** borrador inicial (dos motores, fases F0–F4, cinco decisiones).
- **Rev. 1 (borrador):** correcciones de estado real (repo propio, toolchain, ~520k archivos, AppData fuera, presupuestos de disco).
- **Rev. 2 (consenso):** revisión GLM-5.3-flash; se incorporan atomicidad explícita, separación ruta original/plegada, walker Windows propio, watcher por resolución de estado, upsert Tantivy, share violations y justificación de USN Journal en F4; se rechazan afirmaciones basadas en lectura parcial.
- **Rev. 3:** GUI para usuarios sin conocimientos técnicos, mockup de referencia, alcance de misión 1 (F0–F2) y preparación de issue #1 para Pi Engineering Team
- **Rev. 4 (esta):** alineación con la visión integral ([`VISION.md`](VISION.md)), marco II/POI/DOI/ACA ([`PRINCIPIOS.md`](PRINCIPIOS.md)), hallazgos de la auditoría de WinRust ([`AUDITORIA-WINRUST.md`](AUDITORIA-WINRUST.md)) y hoja de ruta por capacidades ([`HOJA-DE-RUTA.md`](HOJA-DE-RUTA.md)); decisión 10 revisada (extracción aislada y manifest robusto) y F4 reconsiderado sin romper las invariantes del núcleo.

---

## 11. Cómo arrancar la sesión de construcción

1. Clonar/abrir `https://github.com/RoyoTech/RoyoFind` en una máquina Windows con el toolchain del §2.
2. Verificar la base: `scripts\verify.cmd` (fmt, clippy, test).
3. Comprobar que la issue #1 está abierta, con labels `status:ready` y `priority:high`.
4. Abrir el Issue correspondiente en GitHub, crear una rama desde `main` y ejecutar `scripts\verify.cmd` antes de proponer el Pull Request.
5. Aprobar el diseño del Diseñador cuando pida `approve_design`; tras BUILD/VERIFY, aceptar la entrega cuando QA esté en verde.
