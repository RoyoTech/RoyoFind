# RoyoFind

Buscador de archivos nativo para Windows escrito en Rust. Indexa nombres de archivo y evoluciona hacia una plataforma modular de productividad (búsqueda en contenido, lanzador, atajos, almacenamiento y utilidades), sin depender de Windows Search ni de servicios externos.

La interfaz está pensada para que cualquier persona del equipo pueda usarla sin consola: se abre una ventana, se escribe y se abre el resultado.

## Descarga gratuita para Windows — sin instalar nada

### 👉 [Descarga RoyoFind v1.0.0 aquí](https://github.com/RoyoTech/RoyoFind/releases/download/v1.0.0/RoyoFind-v1.0.0-win64.zip)

1. Haz clic en el enlace de arriba para descargar el archivo `RoyoFind-v1.0.0-win64.zip`.
2. Ábrelo (descomprimir) en cualquier carpeta.
3. Haz doble clic en `busca.exe`. ¡Ya está! La primera vez tardará un momento en preparar el índice; después solo tienes que escribir lo que buscas y abrir el archivo con doble clic.

No necesitas saber de informática: sin terminal, sin instalar programas, sin permisos de administrador. Solo Windows 10 u 11 de 64 bits.

### Si Windows te muestra una pantalla azul («Windows protegió tu PC»)

No te asustes: es normal. Windows avisa así con cualquier programa nuevo que no lleva una firma comercial (firmar un programa cuesta dinero, y RoyoFind es gratis). **No significa que tenga un virus**: todo el código está publicado en este mismo repositorio para que cualquiera pueda revisarlo.

Para abrirlo, solo la primera vez:

1. En la ventana azul, pulsa **«Más información»**.
2. Pulsa el botón **«Ejecutar de todas formas»**.
3. Si Windows pregunta «¿Permitir que esta aplicación haga cambios?», pulsa **Sí**.

A partir de ahí, ya podrás abrir RoyoFind con doble clic como siempre, sin avisos.

El enlace directo es: https://github.com/RoyoTech/RoyoFind/releases/download/v1.0.0/RoyoFind-v1.0.0-win64.zip

## Así se ve RoyoFind y cómo se busca

Al abrir RoyoFind solo hay que escribir lo que buscas en el campo de arriba:

![Ventana principal de RoyoFind](docs/img/royofind-ventana.png)

Por ejemplo, si escribes `PL0001`, el archivo aparece al momento en la lista:

![Búsqueda de PL0001 en RoyoFind con el resultado PL0001.pdf](docs/img/royofind-busqueda.png)

- Abres RoyoFind y escribes parte del nombre, por ejemplo `PL0001` o `informe`. No hace falta escribirlo entero.
- Da igual que escribas con tilde o sin tilde: `instalacion` encuentra `Instalación` igual.
- Si escribes dos palabras, como `informe instalacion`, acotas más la búsqueda.
- Con las pestañas Todo / PDF / Word / Texto filtras por tipo de archivo.
- Doble clic abre el archivo. El botón Carpeta abre la carpeta donde está. La tecla Esc limpia lo que hayas escrito.
- La primera vez RoyoFind prepara el índice solo (puede tardar unos minutos si tienes muchos archivos); después se mantiene actualizado solo.

<sub>Capturas reales de la aplicación con archivos de ejemplo. En tu equipo verás tus archivos.</sub>

## Estado

**v1.0.0 (MVP, misión 1 — issue #3 rev. 4): código completo, pendiente de QA independiente y de la prueba manual en Windows limpio.**
Implementadas las fases F0–F2 de [`docs/PLAN.md`](docs/PLAN.md): índice de nombres `names.idx` (mmap propio, escritura atómica), CLI `busca` (indexar, buscar, vigilar, estado, bench), watcher de frescura y GUI mínima en español con indexación inicial automática.

| Documento | Contenido |
|---|---|
| [`docs/VISION.md`](docs/VISION.md) | Visión estratégica integral y límites de arquitectura (rev. 1) |
| [`docs/PRINCIPIOS.md`](docs/PRINCIPIOS.md) | Marco rector: II, POI, DOI y ACA |
| [`docs/HOJA-DE-RUTA.md`](docs/HOJA-DE-RUTA.md) | Hoja de ruta progresiva F0–F6 con criterios de aceptación |
| [`docs/AUDITORIA-WINRUST.md`](docs/AUDITORIA-WINRUST.md) | Auditoría técnica de WinRust y mapa de reutilización |
| [`docs/REUTILIZACION.md`](docs/REUTILIZACION.md) | Procedencia, licencias y atribuciones del código reutilizado |
| [`docs/adr/`](docs/adr/) | Decisiones arquitectónicas registradas (ADR-0001..0004) |
| [`docs/PLAN.md`](docs/PLAN.md) | Plan técnico del núcleo (rev. 4): alcance, arquitectura, fases, puertas y riesgos |
| [`docs/UI.md`](docs/UI.md) | Especificación de la ventana de búsqueda, estados y recorrido manual |
| [`docs/ui/mockup.png`](docs/ui/mockup.png) | Mockup visual de referencia |
| [`docs/handoffs/2026-12-22-inicio-royofind-handoff.md`](docs/handoffs/2026-12-22-inicio-royofind-handoff.md) | Traspaso de la sesión de planificación a la sesión de construcción |
| [`docs/issues/003-mvp-rev4.md`](docs/issues/003-mvp-rev4.md) | Contrato vigente de la misión 1 (issue #3, rev. 4, 17 criterios) |
| [`docs/issues/001-mvp-nombres.md`](docs/issues/001-mvp-nombres.md) | Copia versionada del issue #1 (sustituido por la rev. 4) |
| [`docs/qa-v1.md`](docs/qa-v1.md) | Matriz AC-1..AC-17 con la evidencia obtenida y limitaciones conocidas |
| [`docs/bench/v1.md`](docs/bench/v1.md) | Informe de rendimiento reproducible (AC-4/AC-14) y huella del paquete portable |
| [`LEEME.txt`](LEEME.txt) | Léeme del paquete portable `RoyoFind-v1.0.0-win64.zip` |

## Paquete portable (Windows x64)

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\package.ps1
```

Genera `RoyoFind-v1.0.0-win64.zip` en la raíz del repositorio con **solo** `busca.exe`
(CRT estático: no requiere Rust ni redistribuible VC++) y `LEEME.txt`, comprueba la
lista exacta de entradas, los SHA256 e imprime la huella del zip. El artefacto y el
staging `dist\` están ignorados por git: se regeneran con el script.

## Estructura

- `src/` — crate `royofind`; binario `busca` (`busca.exe`).
  - Sin argumentos: abre la ventana gráfica (GUI).
  - Con argumentos: CLI (`busca indexar`, `busca <consulta>`, `busca vigilar`, `busca estado`, `busca bench --sintetico`; `busca --texto` se rechaza en v1).
  - `src/index/` — formato `names.idx`/`names.delta` (codec con CRC y validación estricta, almacén mmap, publicación atómica y lock de escritor).
  - `src/walk.rs`, `src/platform.rs` — walker Windows propio y FFI (atributos, reparse points, API de shell).
  - `src/query.rs`, `src/search.rs` — parser de consultas y motor literal + aproximado.
  - `src/watch.rs` — watcher por resolución de estado con debounce.
  - `src/gui/` — ventana egui/eframe.
- `tests/` — integración CLI, watcher y bench con corpus temporales sintéticos.
- `scripts/verify.cmd` — verificación local (fmt, clippy, tests) con el toolchain Rust MSVC.
- `scripts/package.ps1` — empaquetado portable (AC-16).
- `LEEME.txt` — léeme del zip portable.
- `scripts\verify.cmd` — política de verificación del proyecto (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`).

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
