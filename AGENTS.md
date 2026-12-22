# AGENTS.md — RoyoFind

## Proyecto

Buscador de archivos nativo para Windows en Rust. Un solo crate (`royofind`) y un binario (`busca` → `busca.exe`):

- Sin argumentos: abre la GUI (egui/eframe).
- Con argumentos: CLI (`busca indexar`, `busca <consulta>`, `busca vigilar`, `busca estado`, `busca bench`, y en fase 2 `busca --texto`).

El plan vigente y las decisiones técnicas están en [`docs/PLAN.md`](docs/PLAN.md). La especificación de la ventana está en [`docs/UI.md`](docs/UI.md). Si una decisión cambia, se actualiza el plan; no se contradice en silencio.

## Entorno y verificación

- Windows 10/11 x86_64; Rust stable MSVC (`x86_64-pc-windows-msvc`).
- En Git Bash: `export PATH="$HOME/.cargo/bin:$PATH"`.
- Verificación obligatoria antes de entregar:
  ```bash
  cargo fmt --check
  cargo clippy --all-targets -- -D warnings
  cargo test
  ```
  En Windows se ejecutan con `scripts\verify.cmd` (antepone `%USERPROFILE%\.cargo\bin` al PATH). `.pi/engineering-team/config.json` declara esos tres comandos; **no se modifica durante una misión de Pi Engineering Team**.
- `cargo build --release` debe producir `target\release\busca.exe`.

## Invariantes que no se negocian

1. Índice de nombres en `%LOCALAPPDATA%\RoyoFind\names.idx`, binario mmap propio, escritura atómica (tmp + sync + rename), validación de magic/versión/bounds/checksum; índice corrupto ⇒ error claro y regenerar, nunca panic.
2. Se guarda la ruta original en WTF-8 (`OsStr`) para mostrar/abrir y una ruta plegada derivada solo para búsqueda (minúsculas Unicode + NFKD sin marcas). La ruta original nunca se normaliza.
3. La búsqueda por defecto coincide sobre el **nombre base**; `ruta:` busca en la ruta completa. Términos posicionales = AND; comillas = frase contigua.
4. Exclusiones por defecto: AppData, `.git`, `node_modules`, `target`, `vendor`, `.venv`, `.rustup`, `.cargo`, `.cache`, `.npm`, `.bun`, `$Recycle.Bin`, `System Volume Information`, Temp, cachés y el propio índice. Configurable en `%APPDATA%\RoyoFind\config.toml`.
5. No seguir enlaces simbólicos, junctions ni mount points de directorio; los Cloud Files (Dropbox/OneDrive) se atraviesan como directorios normales.
6. Contenido y placeholders cloud: nunca abrir/leer un placeholder (`OFFLINE`, `RECALL_ON_OPEN`, `RECALL_ON_DATA_ACCESS`); usar `FILE_FLAG_OPEN_NO_RECALL` al leer contenido. Los nombres se indexan siempre.
7. Todo local: sin red, sin telemetría, sin cuentas, sin administrador. Los tests usan corpus sintético temporal; nunca recorren el perfil real ni rutas personales.
8. El repo público no debe contener nombres de usuario, rutas personales, archivos reales ni credenciales. Los golden locales se ejecutan fuera del repo y solo se versionan métricas agregadas.
9. UI y mensajes de usuario en español. La GUI no muestra terminal ni configuración avanzada; apertura de archivos/carpetas con la API de Windows, nunca con comandos construidos desde la consulta.
10. El repo es independiente; no se toca el repositorio padre que lo contiene. Los worktrees de Pi Engineering Team (`.pi/engineering-team/worktrees/`) no se versionan.

## Alcance por misión

- **Misión 1 (issue #1):** F0–F2 del plan: esqueleto, índice de nombres, CLI, watcher y GUI mínima. No incluye búsqueda de contenido/PDF/Tantivy ni OCR.
- **Misión 2 (issue posterior):** F3: Tantivy, extractores PDF/TXT/MD/DOCX, snippets, sync incremental.
- **F4:** solo con necesidad demostrada.

## Verificación y datos

- `busca bench --sintetico --registros 500000 --json` es el benchmark reproducible sin datos personales.
- Golden local (37 PDF por nombre, 25 hits de contenido) se valida en la máquina del owner contra `fd -i` y `pdftotext` + `rg`; no se commitea.
- Presupuesto de disco: índice de nombres ≤ 200 MB para ~520k; contenido ≤ 2 GB configurable; `target/` limpio al cerrar.
