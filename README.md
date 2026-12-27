# RoyoFind

Buscador de archivos, contenido documental y lanzador rápido nativo para Windows escrito en Rust. Local-first: sin depender de Windows Search, sin red, sin telemetría y sin permisos de administrador.

La interfaz está pensada para que cualquier persona pueda usarla sin consola: se abre una ventana (o se invoca con un atajo global opcional), se escribe y se abre el archivo, documento o aplicación al instante.

## Descarga e instalación para Windows (recomendado)

### 👉 [Descargar instalador RoyoFind-Setup-v1.2.2.exe](https://github.com/RoyoTech/RoyoFind/releases/download/v1.2.2/RoyoFind-Setup-v1.2.2.exe)

1. Haz clic en el enlace de arriba para descargar **`RoyoFind-Setup-v1.2.2.exe`**.
2. Ábrelo con doble clic y sigue el asistente (no pide administrador ni consola).
3. **Listo.** RoyoFind queda instalado, arranca silencioso con Windows y **`Ctrl + Alt + F`** funciona al instante desde cualquier ventana sin tener que abrir nada a mano.

- En el **Menú de Inicio** tendrás: **RoyoFind**, **Actualizar RoyoFind** (actualiza desde GitHub Releases con backup de rollback) y **Desinstalar RoyoFind** (también desde *Aplicaciones instaladas* de Windows).
- Para cambiar o desactivar el atajo: `%APPDATA%\RoyoFind\shortcuts.txt` (`launch_search = Ctrl+Alt+F` o `launch_search = none`).

### Alternativas

- **Instalación por PowerShell (sin admin)**:
  ```powershell
  irm https://raw.githubusercontent.com/RoyoTech/RoyoFind/main/scripts/install.ps1 | iex
  ```
- **Versión portable (zip, sin instalar nada)**: [RoyoFind-v1.2.2-win64.zip](https://github.com/RoyoTech/RoyoFind/releases/download/v1.2.2/RoyoFind-v1.2.2-win64.zip)
2. Descomprime el archivo en cualquier carpeta (por ejemplo `%LOCALAPPDATA%\Programs\RoyoFind\`).
3. Haz doble clic en `busca.exe`. La primera vez prepara el índice automáticamente; después busca al instante y se mantiene actualizado solo.

No requiere Rust, instalador ni permisos de administrador. Solo Windows 10 u 11 de 64 bits (x86_64).

### Si Windows te muestra una pantalla azul («Windows protegió tu PC»)

Es normal: Windows avisa así con cualquier programa nuevo sin firma comercial (RoyoFind es gratuito y su código está abierto en este repositorio). **No significa que tenga un virus**.

Solo la primera vez:
1. Pulsa **«Más información»**.
2. Pulsa **«Ejecutar de todas formas»**.
3. Si Windows pregunta por permisos, pulsa **Sí**.

Enlace directo: https://github.com/RoyoTech/RoyoFind/releases/download/v1.2.2/RoyoFind-v1.2.2-win64.zip

## Cómo funciona (en 4 pasos)

![Cómo funciona RoyoFind — infografía de 4 pasos](docs/img/royofind-infografia.png)

## Qué incluye v1.2.2

- **Búsqueda instantánea de nombres** con índice compacto propio **`names.idx` v2** (mmap solo lectura, escritura atómica, CRC y migración automática `v1 → v2`).
- **Tolerante a tildes, `ñ` y mayúsculas** (plegado Unicode NFKD preservando byte a byte la ruta original en WTF-8).
- **Filtros avanzados**: `ext:pdf,docx`, `-ext:tmp`, `tamano:>1mb` / `tamaño:>1mb`, `fecha:>2026-01-01`, `ruta:Proyectos`, frases entre comillas (`"informe 2024"`), `--exacto` y `--difuso`.
- **Búsqueda en contenido documental** (Tantivy + extracción aislada en proceso hijo con `FILE_FLAG_OPEN_NO_RECALL` para PDF, DOC, XLS, PPT, DOCX, XLSX, PPTX, TXT, MD, etc.), disponible tanto por CLI (`busca --texto`) como en la GUI (checkbox **`Contenido`** de carga perezosa con snippets reales).
- **Lanzador rápido de aplicaciones** del Menú de Inicio (`.lnk`, sin seguir symlinks/junctions) integrado en la GUI como barra `Apps:` al buscar.
- **Atajo global activo por defecto (`Ctrl+Alt+F`)** y modo silencioso **`busca.exe --oculto`**: configurable/desactivable en `%APPDATA%\RoyoFind\shortcuts.txt` (`launch_search = none`).
- **Instalador, actualizador y desinstalador de usuario** en `scripts/` (`install.ps1`, `update.ps1`, `uninstall.ps1`).
- **Daemon residente opcional** (`busca --daemon`) sobre named pipe local (`\\.\pipe\royofind`).
- **Frescura en vivo**: watcher con debounce (~500 ms), overlay *delta* atómico y compactación automática a v2.
- **Seguridad con la nube**: indexa los nombres de OneDrive/Dropbox, pero nunca abre ni hidrata placeholders al extraer contenido y pide confirmación antes de abrirlos.

## Así se ve RoyoFind

![Ventana principal de RoyoFind](docs/img/royofind-ventana.png)

![Búsqueda de PL0001 en RoyoFind con el resultado PL0001.pdf](docs/img/royofind-busqueda.png)

- Escribe parte del nombre (ej. `PL0001` o `informe instalacion`); da igual con o sin tildes.
- Usa las pestañas **Todo / PDF / Word / Texto**, el selector **Buscar en:**, **Ordenar:** o marca **`Contenido`** para buscar dentro del texto de documentos indexados.
- Si lo escrito coincide con una app instalada, aparece en la barra **`Apps:`** para lanzarla con un clic.
- Doble clic o `Enter` abre el archivo; **`Carpeta`** abre el Explorador marcándolo; `Ctrl+C` copia la ruta; `Esc` limpia la búsqueda.

<sub>Capturas reales de la aplicación con archivos de ejemplo. En tu equipo verás tus archivos.</sub>

## Rendimiento medido (500.000 registros sintéticos)

Reproducible con `busca bench --sintetico --registros 500000 --json` (semilla 42, sin datos personales):

| Métrica | v1 ([`docs/bench/v1.md`](docs/bench/v1.md)) | v2 (v1.1.0) | Cambio |
| --- | --- | --- | --- |
| Tamaño del índice (`names.idx`) | 90.379.913 B (86,2 MiB) | **34.315.954 B (32,7 MiB)** | **−62,0 %** |
| RSS lector aislado | 100.163.584 B (95,5 MiB) | **44.937.216 B (42,9 MiB)** | **−55,1 %** |
| Proceso CLI p50 | 125,1 ms | **101,8 ms** | **−18,7 %** |
| Proceso CLI p95 | 138,8 ms | **118,4 ms** | **−14,7 %** |
| Construcción 500k | 2.149 ms | **1.867 ms** | **−13,1 %** |
| Motor en caliente p50 / p95 | 3,68 / 6,54 ms | **4,22 / 15,40 ms** | < 30 ms deseable |

## Uso por CLI

```powershell
busca.exe                                 # Abre la GUI
busca.exe indexar [-v]                    # Reconstruye names.idx (v2) y sincroniza contenido
busca.exe informe ext:pdf tamano:>1mb     # Busca por nombre con filtros
busca.exe "acta 2025" --json              # Salida JSON v1 estable
busca.exe --texto "palabra clave"         # Busca dentro de documentos indexados
busca.exe vigilar [-v]                    # Vigila cambios en primer plano
busca.exe estado                          # Formato (v2), registros, generación y tamaño
busca.exe --daemon                        # Inicia daemon residente en named pipe local
busca.exe bench --sintetico --registros 500000 --json
```

Códigos de salida: `0` éxito / con resultados · `1` sin coincidencias · `2` error de uso o datos.

## Estructura del proyecto

- `src/` — crate `royofind`; único binario `busca` (`busca.exe`).
  - `src/index/` — `codec.rs` (v1 lectura/delta), `codec_v2.rs` (formato compacto v2 con CRC y validación paralela), `store.rs` (snapshot, migración automática `v1 → v2`, publicación atómica y lock exclusivo).
  - `src/walk.rs`, `src/platform.rs` — walker Windows (`FindFirstFileExW`), WTF-8, reparse points, shell APIs y portapapeles.
  - `src/query.rs`, `src/search.rs` — parser de consultas/filtros y motor paralelo `memmem` + fallback fuzzy.
  - `src/watch.rs` — watcher por resolución de estado con debounce y reconciliación.
  - `src/content/`, `src/extract.rs`, `src/extract/worksheet.rs` — índice Tantivy con snippets y extracción aislada en proceso hijo (`FILE_FLAG_OPEN_NO_RECALL`).
  - `src/daemon.rs`, `src/ipc/` — daemon de usuario y named pipe local con watchdog `CancelSynchronousIo`.
  - `src/apps/`, `src/shortcuts/` — catálogo de apps del Menú de Inicio y atajos globales opt-in.
  - `src/gui/` — interfaz gráfica `egui`/`eframe`.
  - `src/shell.rs`, `src/config.rs`, `src/bench.rs`, `src/cli.rs`.
- `tests/` — integración CLI, watcher y bench con corpus temporales sintéticos.
- `scripts/verify.cmd` — verificación local (`fmt`, `clippy`, `test`).
- `scripts/package.ps1` — empaquetado portable `RoyoFind-v1.1.0-win64.zip`.

## Documentación

| Documento | Contenido |
|---|---|
| [`docs/PLAN.md`](docs/PLAN.md) | Plan técnico (rev. 4), visión estratégica, arquitectura, fases y decisiones |
| [`docs/UI.md`](docs/UI.md) | Especificación de la ventana de búsqueda |
| [`docs/bench/v1.md`](docs/bench/v1.md) | Línea base v1 de rendimiento reproducible |
| [`docs/qa-v1.md`](docs/qa-v1.md) | Matriz histórica AC-1..AC-17 del MVP v1 |
| [`LEEME.txt`](LEEME.txt) | Léeme incluido dentro del zip portable `RoyoFind-v1.2.2-win64.zip` |

## Visión estratégica

RoyoFind evoluciona de forma autónoma (Ingeniería de Intención, POI, DOI y ACA) hacia un entorno modular de productividad para Windows en Rust, usando [WinRust](https://github.com/HuhDept/WinRust) como referencia competitiva y reutilizando componentes solo cuando aporte valor técnico y respete licencias y atribuciones.

## Desarrollo y verificación

- Windows 10/11 x86_64 y Rust stable `x86_64-pc-windows-msvc` (VS Build Tools + Windows SDK).
- En Git Bash: `export PATH="$HOME/.cargo/bin:$PATH"`.
- Verificación obligatoria:
  ```bash
  cargo fmt --check
  cargo clippy --all-targets -- -D warnings
  cargo test
  ```
- Compilación y paquete portable:
  ```powershell
  cargo build --release
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\package.ps1 -SkipBuild
  ```

## Privacidad

Todo se guarda localmente en el perfil del usuario: índice en `%LOCALAPPDATA%\RoyoFind\` y configuración opcional (`config.toml`, `shortcuts.txt`) en `%APPDATA%\RoyoFind\`. Sin red, sin telemetría, sin cuentas y sin permisos de administrador.
