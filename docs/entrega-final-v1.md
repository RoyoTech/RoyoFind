# Entrega final RoyoFind v1.0.0

**Fecha de la sesión de entrega:** 2026-12-22 (16:13–16:18 UTC).
**Misión:** run-20261222-81c555c4 (solo entrega: merge, paquete, verificación y evidencia).
**Autorización:** expresa del owner (cuenta `RoyoTech`), «autorizado, hazlo tu», registrada en el enunciado de la misión. No se hizo ningún otro cambio en `main`.

> **Actualización:** la sección 8 (misión run-20261222-16aef46a) completa la colocación del paquete en la raíz del proyecto y publica el Release v1.0.0. El resto del documento se conserva tal como se redactó en run-20261222-81c555c4, con las rutas absolutas de máquina saneadas a rutas relativas al repositorio.

Alcance: **sin cambios funcionales de código**. El único archivo nuevo versionado es este `docs/entrega-final-v1.md`. El producto (código, tests, `docs/qa-v1.md`, `docs/bench/v1.md`) ya fue construido y verificado en la misión run-20261222-8c4b3a7e y aceptado en el candidato `29e732284b2b830ca90b807b0e76483dc2a251cb`.

## 1. Merge del PR #4

| Dato | Valor |
| --- | --- |
| Repositorio | `RoyoTech/RoyoFind` |
| PR | #4 — «Entrega: MVP v1: buscador de archivos RoyoFind (índice de nombres, CLI, watcher y GUI mínima) — contrato consolidado rev. 4 (#3)» |
| Estado previo | `OPEN`, base `main`, head `29e732284b2b830ca90b807b0e76483dc2a251cb`, `mergeable: MERGEABLE` |
| Método | `gh pr merge 4 --repo RoyoTech/RoyoFind --merge` (**merge commit**, sin squash: conserva el commit candidato en la historia) |
| Estado posterior | `MERGED` (`mergedAt` 2026-12-22T16:13:27Z, `mergedBy` RoyoTech) |
| **SHA de merge (origin/main)** | `390189eed627ea2a6223cffed58b035d62d9f966` |
| Commit candidato (segundo padre) | `29e732284b2b830ca90b807b0e76483dc2a251cb` |
| Primer padre | `180d634f4856195df259ac0cbc48795435ae5cef` |

**Confirmación del árbol fusionado:** el árbol de `origin/main` (`390189e…`) es `d6e0cd2d2b6612095f22173aeb163f13666227c0`, idéntico al árbol del candidato `29e7322…`:

```
$ git rev-parse origin/main^{tree}
d6e0cd2d2b6612095f22173aeb163f13666227c0
$ git rev-parse 29e732284b2b830ca90b807b0e76483dc2a251cb^{tree}
d6e0cd2d2b6612095f22173aeb163f13666227c0
$ git diff --stat 29e7322 origin/main      # sin salida: árboles idénticos
```

## 2. Sincronización del worktree

`git fetch origin --prune` trajo `180d634..390189e main -> origin/main`. El worktree de misión estaba en HEAD detached sobre `180d634` y no tenía cambios propios de contenido (solo diferencias de fin de línea CRLF/LF, sin diff). Se avanzó con `git reset --hard origin/main` → `390189eed627ea2a6223cffed58b035d62d9f966`. Sin pérdida de trabajo propio.

## 3. Verificación en el árbol fusionado (`390189e`)

Entorno: Windows 11 x86_64, `rustc 1.97.1 (8bab26f4f 2026-07-14)`, `cargo 1.97.1 (c980f4866 2026-06-30)`, host `x86_64-pc-windows-msvc`, `Cargo.toml` versión `1.0.0`.

| Comando | Resultado |
| --- | --- |
| `scripts\verify.cmd fmt --check` | OK, exit 0 (sin diferencias) |
| `scripts\verify.cmd clippy --all-targets -- -D warnings` | OK, exit 0, 0 warnings (`Finished dev profile … in 35.65s`) |
| `scripts\verify.cmd test` | OK, exit 0: **37 tests, 0 fallos** (29 unitarios del binario + 4 CLI + 3 watcher + 1 bench) |

Salida de `test`:

```
running 29 tests   → test result: ok. 29 passed; 0 failed; 0 ignored
running 1 test     → test result: ok. 1 passed;  0 failed; 0 ignored
running 4 tests    → test result: ok. 4 passed;  0 failed; 0 ignored
running 3 tests    → test result: ok. 3 passed;  0 failed; 0 ignored
```

## 4. Paquete portable `RoyoFind-v1.0.0-win64.zip`

Generado con `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\package.ps1` sobre el árbol fusionado (compila `cargo build --release --locked`, prepara staging limpio en `dist\` —ignorado por git—, comprime solo `busca.exe` y `LEEME.txt` en la raíz, reextrae y compara SHA256). Exit 0.

| Artefacto | Tamaño | SHA256 |
| --- | --- | --- |
| `RoyoFind-v1.0.0-win64.zip` (raíz del worktree) | 2.801.448 bytes | `46E6192C44770A06700B004B55048F8339F2DB924BE2D5B307458BE0EC14FC70` |
| `busca.exe` (extraído / staging `dist\RoyoFind-v1.0.0-win64\busca.exe`) | 6.135.808 bytes | `EE469F06567AD4439E17456934C6358BA2FAE92B01895BD7440031A0C07DE3C5` |
| `LEEME.txt` (extraído / raíz del repo) | 3.888 bytes | — |

**Lista exacta de entradas del zip** (leída con `System.IO.Compression.ZipFile::OpenRead`, ambas en la raíz, sin carpetas):

```
entry: busca.exe  6135808 bytes
entry: LEEME.txt    3888 bytes
```

El `busca.exe` extraído del zip en `dist\smoke\extraido\busca.exe` tiene SHA256 `EE469F06567AD4439E17456934C6358BA2FAE92B01895BD7440031A0C07DE3C5`, idéntico al del staging (verificado también por el paso 7 de `package.ps1`).

Nota: el zip de esta sesión (2.801.448 B) difiere en unos pocos bytes del generado durante el BUILD (2.801.424 B, SHA256 `F3A631CF…91AA61`, registrado en `docs/qa-v1.md`): ni el binario MSVC ni `Compress-Archive` son reproducibles byte a byte. El contenido (2 entradas exactas) y el `busca.exe` resultante (mismo tamaño 6.135.808 B) son equivalentes.

### Copia en la raíz del checkout principal — no ejecutada en esta sesión (resuelta en la sección 8)

La copia del zip a la raíz del checkout principal (`RoyoFind-v1.0.0-win64.zip`) **no se pudo ejecutar** desde esta sesión: el entorno del Builder bloquea cualquier escritura fuera del worktree autorizado (frontera de workspace/DOI), y la raíz del checkout principal queda fuera. Se comprobó además que allí no existe ningún `*.zip` actualmente.

Copia pendiente en aquel momento (desde la raíz del repositorio; ejecutada finalmente en la misión run-20261222-16aef46a, que regeneró el paquete — ver sección 8):

```powershell
Copy-Item -Force `
  ".pi\engineering-team\worktrees\run-20261222-81c555c4\RoyoFind-v1.0.0-win64.zip" `
  "RoyoFind-v1.0.0-win64.zip"
(Get-FileHash "RoyoFind-v1.0.0-win64.zip" -Algorithm SHA256).Hash
# debía devolver 46E6192C44770A06700B004B55048F8339F2DB924BE2D5B307458BE0EC14FC70
```

El artefacto de aquella sesión quedó en la raíz del worktree de esa misión (ignorado por git vía `/RoyoFind-v*-win64.zip`) y en el staging `dist\RoyoFind-v1.0.0-win64\`. Ese worktree fue eliminado después; el paquete vigente vive ahora en la raíz del proyecto y como asset del Release v1.0.0 (sección 8).

## 5. Smoke del `busca.exe` extraído del zip

Directorio temporal aislado dentro del worktree (ignorado por git): `dist\smoke\`. El zip se extrajo a `dist\smoke\extraido\`. **Nunca se usó el perfil real del usuario**: el binario se ejecutó con `ROYOFIND_LOCALAPPDATA=dist\smoke\local`, `ROYOFIND_APPDATA=dist\smoke\roaming` y `ROYOFIND_PERFIL=dist\smoke\perfil` (las mismas variables de aislamiento que usan `tests/common/mod.rs` y `src/config.rs`). Corpus sintético de 3 archivos (`PL0001.pdf`, `documentos\Informe de instalacion.pdf`, `fotos\foto_ñandú.jpg`) creado en ese perfil temporal.

| # | Comando (`busca.exe` extraído del zip) | Exit esperado | Exit obtenido | Salida clave |
| --- | --- | --- | --- | --- |
| S1 | `--version` | 0 | 0 | `RoyoFind 1.0.0 (busca)` |
| S2 | `estado` (sin índice) | 1 | 1 | `Todavía no hay índice. Ejecuta «busca indexar» o abre RoyoFind para crearlo.` |
| S3 | `PL0001` (búsqueda sin índice) | 2 | 2 | `Error: todavía no hay índice. …` |
| S4 | `indexar` | 0 | 0 | `Índice actualizado: 3 archivos · generación 1 · 1295 bytes · 0.0 s` |
| S5 | `estado` (con índice) | 0 | 0 | `Registros vivos: 3`, `Generación: 1`, `Tamaño: 1 KB (1295 bytes: names.idx 1295, names.delta 0)`, `Advertencias: 0 (base completa)` |
| S6 | `informe --solo-rutas` | 0 | 0 | `…\dist\smoke\perfil\documentos\Informe de instalacion.pdf` |
| S7 | `zzz-no-existe-9999 --solo-rutas` | 1 | 1 | `Sin resultados. Prueba con otra palabra o revisa los filtros.` |
| S8 | `PL0001 --json` | 0 | 0 | JSON v1: `{"version":1,"generacion":1,"total":1,"resultados":[{…"nombre":"PL0001.pdf","extension":"pdf","coincidencia":"literal"…}]}` |
| S9 | `bench --sintetico --registros 2000 --json` (entorno aislado nuevo `dist\smoke\bench`) | 0 | 0 | `version=1 registros=2000 semilla=42 muestras=50`; motor p50 0,139 / p95 0,202 ms; CLI p50 78,559 / p95 80,747 ms; `indice_bytes=358551`; `rss_bytes=10092544`; `generacion_ms=19.88` |

Comprobaciones de aislamiento: el entorno del bench quedó **sin** `names.idx` (`Test-Path dist\smoke\bench\local\RoyoFind\names.idx` → `False`), y el índice solo se creó en `dist\smoke\local\RoyoFind\names.idx` tras `indexar`. En ningún momento se tocó `%LOCALAPPDATA%\RoyoFind` ni `%APPDATA%\RoyoFind` reales.

Los códigos de salida coinciden con los que fijan los tests (`tests/cli.rs::consultas_y_salidas`, `tests/bench.rs::esquema_bench_pequeno`).

## 6. Limitaciones heredadas de `docs/qa-v1.md` (no resueltas en esta entrega)

Esta misión no amplió la verificación de producto: solo fusionó, empaquetó y comprobó que lo ya verificado sigue en verde. Siguen vigentes tal como se registraron en [`docs/qa-v1.md`](qa-v1.md):

1. **Recorrido manual de la GUI (AC-6, AC-7, AC-11, AC-15): pendiente.** Falta abrir la ventana y probar interacción real (foco inicial, Esc, flechas, Enter, doble clic, botón Carpeta, scrollbar única, tooltips, Ctrl+C, menú contextual, primer arranque con indexación en segundo plano y reapertura con índice).
2. **Prueba del portable en un Windows limpio sin Rust instalado y sin administrador (AC-16): pendiente.** El binario es CRT estático y no exige VC++, pero no se probó en una VM limpia.
3. **Rendimiento (AC-4) dependiente del equipo:** el p95 de CLI medido en el BUILD fue **138,8 ms frente al objetivo de 150 ms** (margen estrecho, sobre AMD Ryzen 7 7730U); ver [`docs/bench/v1.md`](bench/v1.md). No se repitió el bench de 500.000 registros en esta sesión (solo el smoke de 2.000 registros).
4. **AC-14 parcial:** faltan apertura con GUI visible (< 1 s), respuesta visual/interacción (< 150 ms de frame) y CPU en reposo (< 1 %), que requieren medición con la ventana abierta. No son eliminatorios.
5. **QA independiente de los 17 criterios (AC-10): pendiente** del revisor independiente.
6. **Cloud Files (AC-2, AC-9):** el predicado se validó con atributos sintéticos, no contra un proveedor real (OneDrive/Dropbox).
7. **Disco lleno (AC-17):** el fallo se inyecta en la capa de escritura/sync/rename; no se simuló un volumen lleno real.
8. Limitaciones funcionales de v1.0.0: solo búsqueda por nombre (sin búsqueda en contenido), configuración de raíces solo por `%APPDATA%\RoyoFind\config.toml`, sin icono en bandeja/autostart/instalador firmado.

## 7. Resumen de lo ejecutado y de lo no ejecutado

Ejecutado en esta sesión:

- Verificación del estado del PR #4 y merge con `--merge` → `390189eed627ea2a6223cffed58b035d62d9f966`; árbol de `origin/main` idéntico al del candidato `29e7322…`.
- `git fetch` + `git reset --hard origin/main` en el worktree de misión.
- `scripts\verify.cmd fmt --check`, `clippy --all-targets -- -D warnings`, `test` (37 tests) → todo en verde sobre el árbol fusionado, antes y después de añadir este documento.
- `scripts\package.ps1` → `RoyoFind-v1.0.0-win64.zip` con exactamente `busca.exe` y `LEEME.txt` en la raíz; SHA256 y tamaños arriba.
- Smoke CLI del `busca.exe` extraído del zip en entorno temporal aislado (S1–S9).

No ejecutado en esta sesión (no se marca como hecho):

- La **copia del zip a la raíz del checkout principal** (bloqueada por la frontera de workspace del Builder; comando indicado en la sección 4). **Resuelta en la misión run-20261222-16aef46a — ver sección 8.**
- El bench sintético grande de 500.000 registros y las mediciones de rendimiento con GUI visible.
- Cualquier prueba manual de GUI o en Windows limpio.

## 8. Colocación en raíz y Release v1.0.0 (run-20261222-16aef46a)

**Fecha de la sesión:** 2026-12-22 (16:26–16:33 UTC).
**Misión:** run-20261222-16aef46a — cierre final sobre la raíz del repositorio (rama `main`, **sin worktree**). Autorización expresa del owner para commitear y pushear a `main` y para publicar el GitHub Release. **Sin cambios funcionales de código**: el único archivo versionado nuevo o modificado sigue siendo este `docs/entrega-final-v1.md`.

### 8.1 Alineación del checkout

| Comprobación | Resultado |
| --- | --- |
| `git status --short --branch` inicial | `## main...origin/main` — limpio, sin cambios ajenos sin commitear |
| `git rev-parse HEAD` | `390189eed627ea2a6223cffed58b035d62d9f966` |
| `git log --oneline -3 origin/main` | `390189e Merge pull request #4 …` · `29e7322 pi: candidate run-20261222-8c4b3a7e` · `180d634 docs: escapar tabla del issue #1` |
| HEAD frente a origin/main | idénticos: el checkout principal ya estaba alineado a `390189e` tras el fast-forward del owner; no hizo falta `reset`, `stash` ni `fetch` |
| Worktree de la misión anterior | eliminado (`.pi/engineering-team/worktrees/` vacío); este documento se recuperó de `.pi/engineering-team/runs/run-20261222-81c555c4/build.diff` y se saneó |

### 8.2 Paquete en la raíz del proyecto (generado en esta sesión)

Generado en la raíz del checkout con `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\package.ps1` sobre `main` = `390189e` (compilación release completa con `cargo build --release --locked`; `rustc 1.97.1` / `cargo 1.97.1`, host `x86_64-pc-windows-msvc`). Exit 0; el propio script reextrae el zip y compara SHA256.

| Artefacto | Tamaño | SHA256 |
| --- | --- | --- |
| `RoyoFind-v1.0.0-win64.zip` (raíz del proyecto) | 2.801.380 bytes | `59AA6DA9F13B8CEC593394ABB5E1FA838A0174B79E2C9A8EE355E7ACB5FFAA36` |
| `busca.exe` (extraído del zip / `dist\RoyoFind-v1.0.0-win64\busca.exe`) | 6.135.808 bytes | `819D84D4F35FB4A59791FC5AC75CC1167CD09E441F1B83F75D76FF515DCDF6D8` |
| `LEEME.txt` (extraído del zip / raíz del repo) | 3.888 bytes | `F9812ACBF821F955F4C852E40DEA969A47DDF0F85FB41DDE16B125D4317A5C17` |

**Lista exacta de entradas del zip** (`System.IO.Compression.ZipFile::OpenRead`, recomputada en esta sesión; 2 entradas en la raíz, sin carpetas):

```
entry: busca.exe  6135808 bytes
entry: LEEME.txt     3888 bytes
```

**Smoke del `busca.exe` extraído del zip** en un directorio temporal (`%TEMP%\rofind-smoke-*`) con el entorno aislado (`ROYOFIND_LOCALAPPDATA`, `ROYOFIND_APPDATA`, `ROYOFIND_PERFIL` apuntando a ese temporal; **nunca el perfil real**):

| Comando | Exit | Salida |
| --- | --- | --- |
| `busca.exe --version` | 0 | `RoyoFind 1.0.0 (busca)` (stderr vacío) |

Tras el smoke, `%LOCALAPPDATA%\RoyoFind` real no existe (perfil real intacto) y el temporal se eliminó.

**No reproducibilidad byte a byte:** el zip de esta sesión (2.801.380 B, SHA256 `59AA6DA9…`) y su `busca.exe` (6.135.808 B, SHA256 `819D84D4…`) difieren en hash de los de run-20261222-81c555c4 (zip 2.801.448 B, SHA256 `46E6192C…`; exe 6.135.808 B, SHA256 `EE469F06…`) y de los del BUILD (`docs/qa-v1.md`, zip 2.801.424 B, SHA256 `F3A631CF…`): ni el enlazador MSVC ni `Compress-Archive` son reproducibles byte a byte. El contenido (2 entradas exactas), el tamaño del `busca.exe` y el comportamiento verificado son equivalentes.

### 8.3 Release v1.0.0 en GitHub

`gh release view v1.0.0 --repo RoyoTech/RoyoFind` → el release no existía (salida: `release not found`). Se creó con `gh release create v1.0.0 RoyoFind-v1.0.0-win64.zip --repo RoyoTech/RoyoFind --target main --title "RoyoFind v1.0.0" --notes "…"` (exit 0).

| Dato | Valor |
| --- | --- |
| Release (URL) | https://github.com/RoyoTech/RoyoFind/releases/tag/v1.0.0 |
| Tag | `v1.0.0` → `390189eed627ea2a6223cffed58b035d62d9f966` (`main` fusionado) |
| Título | RoyoFind v1.0.0 |
| Publicado | 2026-12-22T16:29:35Z (no draft, no prerelease) |
| Asset (descarga directa) | https://github.com/RoyoTech/RoyoFind/releases/download/v1.0.0/RoyoFind-v1.0.0-win64.zip |
| Asset — nombre / tamaño | `RoyoFind-v1.0.0-win64.zip` / 2.801.380 bytes |
| Asset — digest (API) | `sha256:59aa6da9f13b8cec593394abb5e1fa838a0174b79e2c9a8ee355e7acb5ffaa36` — **coincide** con el SHA256 del zip local |

### 8.4 Barrido de sanitización (repositorio público)

| Comprobación | Resultado |
| --- | --- |
| `git grep -I -i` sobre el árbol versionado (38 archivos): nombre de pila del owner y patrones de ruta de perfil de usuario (prefijo de disco + carpeta de usuarios) | 0 coincidencias |
| Patrones de credenciales en el árbol versionado: `ghp_`, `gho_`, `ghs_`, `github_pat_`, `AKIA…`, `-----BEGIN … PRIVATE KEY`, `token`, `secret`, `password`, `api_key`, `bearer` | 0 coincidencias |
| Correos electrónicos en el árbol versionado | 0 coincidencias |
| Rutas absolutas de máquina en el texto heredado | 5 apariciones del prefijo de disco del árbol de trabajo del owner sustituidas por rutas relativas al repositorio; 0 rutas de perfil de usuario en el origen |
| Barrido del documento final `docs/entrega-final-v1.md` antes del commit | 0 rutas de usuario, 0 tokens o credenciales, 0 correos, 0 rutas absolutas de máquina |

Cambios de saneado aplicados al texto heredado: (a) las rutas absolutas de máquina → rutas relativas al repositorio (`RoyoFind-v1.0.0-win64.zip`, `.pi\engineering-team\worktrees\run-20261222-81c555c4\…`); (b) el nombre de pila del owner (2 líneas) → su login público `RoyoTech`. El contenido técnico no se alteró.

Verificación posterior al saneado sobre `docs/entrega-final-v1.md`: 0 coincidencias de rutas de perfil de usuario, 0 rutas con prefijo de disco, 0 tokens o credenciales y 0 correos electrónicos.

### 8.5 Estado final del árbol y del artefacto

- `RoyoFind-v1.0.0-win64.zip` permanece en la raíz del proyecto como **artefacto local ignorado por git** (`/RoyoFind-v*-win64.zip` en `.gitignore`), regenerable con `scripts/package.ps1`; además queda publicado como asset del Release v1.0.0. **No está versionado en el repositorio.**
- `dist\` y `target\` (también ignorados) existen solo como restos locales de compilación y empaquetado.
- `scripts\verify.cmd fmt --check` (exit 0), `scripts\verify.cmd clippy --all-targets -- -D warnings` (exit 0, 0 avisos, `Finished dev profile … in 34.48s`) y `scripts\verify.cmd test` (exit 0: **37 tests, 0 fallos** — 29 unitarios + 1 bench + 4 CLI + 3 watcher) en verde sobre el árbol que incluye este documento (mismos resultados que la sección 3).
- Commit de evidencia en `main`: `docs: evidencia de entrega final v1.0.0 y release`, publicado con `git push origin main`. Sin atribución de IA y sin cambios funcionales de código.

## 9. Enlace de descarga visible y asset actualizado (run-20261222-3ded7409)

**Fecha de la sesión:** 2026-12-22 (16:33–16:50 UTC).
**Misión:** run-20261222-3ded7409 — enlace de descarga directo y bien visible en la portada del repositorio (`README.md`) y al principio de `LEEME.txt`, regeneración del paquete portable con el léeme actualizado, sustitución del asset del Release v1.0.0 y registro de la evidencia. Checkout principal sobre `main`, **sin worktree**, partiendo de `63685027366301ea15a3010bf6ca2d2d5bd7a645` (`HEAD == origin/main`). Autorización expresa del owner para commit+push a `main` y para actualizar (`--clobber`) el asset del Release v1.0.0. **Sin cambios funcionales de código**: solo se tocan `README.md`, `LEEME.txt` y este documento.

### 9.1 Cambios de documentación

| Archivo | Cambio | Diff |
| --- | --- | --- |
| `README.md` | Nueva sección `## Descarga gratuita para Windows — sin instalar nada` insertada tras la introducción y **antes** de `## Estado`: enlace destacado `👉 [Descarga RoyoFind v1.0.0 aquí](…)`, 3 pasos numerados (descargar el zip → descomprimirlo en cualquier carpeta → doble clic en `busca.exe`), aviso de que no hace falta saber de informática (sin terminal, sin instalar programas, sin permisos de administrador; solo Windows 10 u 11 de 64 bits) y el enlace directo en texto plano. | +12 líneas, 0 eliminadas |
| `LEEME.txt` | Cabecera `DESCARGA OFICIAL (para compartir o volver a descargar):` insertada al principio, justo tras la línea de título y antes de `QUÉ ES`, con la URL del zip y la nota «si ya tienes este archivo entre manos, ya lo tienes descargado: descomprime y haz doble clic en busca.exe». Resto del léeme intacto (BOM UTF-8 y CRLF conservados). | +4 líneas, 0 eliminadas |

URL del enlace (idéntica en ambos archivos): https://github.com/RoyoTech/RoyoFind/releases/download/v1.0.0/RoyoFind-v1.0.0-win64.zip

### 9.2 Paquete regenerado

`powershell -NoProfile -ExecutionPolicy Bypass -File scripts\package.ps1` sobre `main` = `6368502` (compilación release `cargo build --release --locked`; `rustc 1.97.1` / `cargo 1.97.1`, host `x86_64-pc-windows-msvc`). Exit 0; el propio script reextrae el zip y compara SHA256.

| Artefacto | Tamaño | SHA256 |
| --- | --- | --- |
| `RoyoFind-v1.0.0-win64.zip` (raíz del proyecto) | 2.801.502 bytes | `C3CA5542B2191CBAA944A8578708A39A48B04CCE8952B516F5573A51498C9B65` |
| `busca.exe` (extraído del zip / `dist\RoyoFind-v1.0.0-win64\busca.exe`) | 6.135.808 bytes | `819D84D4F35FB4A59791FC5AC75CC1167CD09E441F1B83F75D76FF515DCDF6D8` |
| `LEEME.txt` (extraído del zip / raíz del repo) | 4.144 bytes | `42F720F7A673F61F57BA09B025F8F9C6DE6CD3BDD0A972841C3BE43DE6B47F67` |

**Lista exacta de entradas del zip** (`System.IO.Compression.ZipFile::OpenRead`, recomputada en esta sesión; 2 entradas en la raíz, sin carpetas):

```
entry: busca.exe  6135808 bytes
entry: LEEME.txt     4144 bytes
```

El `LEEME.txt` extraído del zip tiene el mismo SHA256 que el `LEEME.txt` versionado en la raíz (`42F720F7…`): el paquete lleva ya la cabecera de descarga.

**Smoke del `busca.exe` extraído del zip** en un directorio temporal aislado (`%TEMP%\rofind-smoke-*`) con el entorno aislado (`ROYOFIND_LOCALAPPDATA`, `ROYOFIND_APPDATA`, `ROYOFIND_PERFIL` apuntando a ese temporal; **nunca el perfil real**):

| Comando | Exit | stdout | stderr |
| --- | --- | --- | --- |
| `busca.exe --version` | 0 | `RoyoFind 1.0.0 (busca)` | (vacío) |

Tras el smoke, `%LOCALAPPDATA%\RoyoFind` real no existe (perfil real intacto) y el temporal se eliminó.

**No reproducibilidad byte a byte:** el `busca.exe` de esta sesión (6.135.808 B, SHA256 `819D84D4…`) coincide con el de run-20261222-16aef46a, pero el zip (2.801.502 B, SHA256 `C3CA5542…`) difiere del anterior (2.801.380 B, `59AA6DA9…`): cambia el contenido de `LEEME.txt` (4.144 B frente a 3.888 B) y `Compress-Archive` no es reproducible byte a byte.

### 9.3 Release v1.0.0 actualizado

| Comando | Resultado |
| --- | --- |
| `gh release upload v1.0.0 RoyoFind-v1.0.0-win64.zip --repo RoyoTech/RoyoFind --clobber` | exit 0 |
| `gh release view v1.0.0 --repo RoyoTech/RoyoFind --json url,assets` | asset `RoyoFind-v1.0.0-win64.zip`, 2.801.502 bytes, `digest: sha256:c3ca5542b2191cbaa944a8578708a39a48b04cce8952b516f5573a51498c9b65` |
| `gh release edit v1.0.0 --repo RoyoTech/RoyoFind --notes-file …` | exit 0; cuerpo previo recuperado con `--json body` y conservado íntegro |

| Dato | Valor |
| --- | --- |
| Release (URL) | https://github.com/RoyoTech/RoyoFind/releases/tag/v1.0.0 |
| Asset (descarga directa) | https://github.com/RoyoTech/RoyoFind/releases/download/v1.0.0/RoyoFind-v1.0.0-win64.zip |
| Asset — id / creado | `RA_kwDOWdZKSc42_5Mz` / 2026-12-22T16:40:34Z |
| SHA256 del zip local (recomputado) | `C3CA5542B2191CBAA944A8578708A39A48B04CCE8952B516F5573A51498C9B65` |
| Digest del asset (API de GitHub) | `sha256:c3ca5542b2191cbaa944a8578708a39a48b04cce8952b516f5573a51498c9b65` — **coincide** con el SHA256 del zip local |

El cuerpo del release conserva las notas anteriores y ahora empieza por `Descarga directa del zip: https://github.com/RoyoTech/RoyoFind/releases/download/v1.0.0/RoyoFind-v1.0.0-win64.zip`.

### 9.4 Barrido de sanitización de los 3 archivos tocados

| Comprobación | Resultado |
| --- | --- |
| Rutas de perfil de usuario (prefijo de disco seguido de la carpeta de usuarios, con barra o contrabarra) en `README.md`, `LEEME.txt` y `docs/entrega-final-v1.md` | 0 coincidencias |
| Nombre de usuario local del equipo de desarrollo | 0 coincidencias |
| Rutas absolutas con prefijo de disco (excluyendo las URL `https://`) | 0 coincidencias |
| Credenciales reales (tokens de GitHub con valor, claves de nube con valor, bloques de clave privada, asignaciones de credenciales con valor) | 0 coincidencias |
| Correos electrónicos | 0 coincidencias |

Nota: la búsqueda literal de los nombres genéricos de patrón (`token`, `secret`, `password`, `api_key`, `bearer`, `ghp_`/`gho_`/`ghs_`/`github_pat_`/`AKIA`) solo devuelve las filas de la tabla 8.4 y las notas de este mismo apartado, que los enumeran como texto de la comprobación; no hay ningún valor asociado ni ninguna credencial real en los tres archivos.

### 9.5 Verificación y commit de evidencia

| Comando | Resultado |
| --- | --- |
| `scripts\verify.cmd fmt --check` | OK, exit 0 (sin diferencias) |
| `scripts\verify.cmd clippy --all-targets -- -D warnings` | OK, exit 0, 0 avisos (`Finished dev profile [unoptimized + debuginfo] target(s) in 0.91s`) |
| `scripts\verify.cmd test` | OK, exit 0: **37 tests, 0 fallos** (29 unitarios + 1 bench + 4 CLI + 3 watcher) |

- Commit de evidencia en `main`: `docs: enlace de descarga visible en README y LEEME` (solo `README.md`, `LEEME.txt` y `docs/entrega-final-v1.md`). Sin atribución de IA. Padre: `63685027366301ea15a3010bf6ca2d2d5bd7a645`.
- El SHA del propio commit de evidencia no puede escribirse dentro de sí mismo; se informa en la evidencia de la misión (`submit_build`) y en `git log --oneline -2 origin/main`.
- `git push origin main` → `origin/main` actualizado; árbol limpio salvo los artefactos ignorados (`/RoyoFind-v*-win64.zip`, `/dist/`, `/target/`).
- `RoyoFind-v1.0.0-win64.zip` sigue presente en la raíz del proyecto como artefacto local ignorado por git y como asset del Release v1.0.0.

## 10. Aviso de Windows SmartScreen explicado al primer arranque (run-20261222-748eaf4b)

**Fecha de la sesión:** 2026-12-22 (17:00–17:20 UTC).
**Misión:** run-20261222-748eaf4b — explicar en lenguaje sencillo y bien visible la pantalla azul «Windows protegió tu PC» que Windows puede mostrar al ejecutar `busca.exe` por primera vez, regenerar el paquete portable con el `LEEME.txt` actualizado, sustituir el asset del Release v1.0.0 y anteponer el mismo aviso a las notas del release. Checkout principal sobre `main`, **sin worktree**, partiendo de `01d45ee3166ad5cce6aeeb794594ffc272977e9c` (`HEAD == origin/main`). Autorización expresa del owner para commit+push a `main` y para actualizar (`--clobber`) el asset y las notas del Release v1.0.0. **Sin cambios funcionales de código**: solo se tocan `README.md`, `LEEME.txt` y este documento (además del asset y del cuerpo del Release v1.0.0).

### 10.1 Motivo

Al ejecutar el `busca.exe` descargado, Windows muestra la pantalla azul «Windows protegió tu PC» y el owner temía que los compañeros se asustaran. El motivo es que el ejecutable es nuevo y **no lleva firma comercial Authenticode**: SmartScreen desconfía de los binarios nuevos sin firma ni reputación, y firmar con un certificado EV cuesta dinero, algo no viable para un proyecto gratuito. La mitigación honesta es explicar el aviso en lenguaje para gente común y recordar que todo el código está publicado en este mismo repositorio para que cualquiera pueda revisarlo. El owner ya pulsó «ejecutar» y la aplicación funcionó con normalidad: el aviso es preventivo y **no significa que tenga un virus**.

### 10.2 Textos insertados

| Archivo | Cambio | Diff |
| --- | --- | --- |
| `README.md` | Nuevo apartado `### Si Windows te muestra una pantalla azul («Windows protegió tu PC»)` dentro de la sección de descarga, justo después de los 3 pasos y de la nota de requisitos: es normal con cualquier programa nuevo sin firma comercial (firmar cuesta dinero y RoyoFind es gratis), **no significa que tenga un virus** (código publicado en el repositorio) y los pasos exactos: «Más información» → «Ejecutar de todas formas» → «Sí» si Windows pregunta por permisos, solo la primera vez; después se abre con doble clic como siempre. | +12 líneas, 0 eliminadas |
| `LEEME.txt` | Bloque corto `SI WINDOWS TE MUESTRA «Windows protegió tu PC»:` al principio, justo tras la cabecera `DESCARGA OFICIAL` y antes de `QUÉ ES`: es normal (programa nuevo sin firma comercial; RoyoFind es gratis y su código está abierto en GitHub), no es un virus, «Más información» → «Ejecutar de todas formas» (solo la primera vez) y «Sí» si pregunta por permisos; después, doble clic en `busca.exe` como siempre. BOM UTF-8 y CRLF conservados; el resto del léeme queda intacto. | +3 líneas, 0 eliminadas |
| Notas del Release v1.0.0 | Párrafo antepuesto al cuerpo actual con el mismo aviso en versión de release («¿Windows te muestra la pantalla azul «Windows protegió tu PC»? Es normal.», no es un virus, pasos «Más información» → «Ejecutar de todas formas» y «Sí» si pide permisos, y cierre «Después ya se abre con doble clic en `busca.exe` como siempre.»), seguido de un separador `---` y del **cuerpo previo íntegro** (603 caracteres UTF-8, recuperado con `gh release view --json body` antes de editar y comprobado como subcadena del cuerpo nuevo). | cuerpo 603 → 1.142 caracteres |

Texto insertado en `README.md` (literal):

```text
### Si Windows te muestra una pantalla azul («Windows protegió tu PC»)

No te asustes: es normal. Windows avisa así con cualquier programa nuevo que no lleva una firma comercial (firmar un programa cuesta dinero, y RoyoFind es gratis). **No significa que tenga un virus**: todo el código está publicado en este mismo repositorio para que cualquiera pueda revisarlo.

Para abrirlo, solo la primera vez:

1. En la ventana azul, pulsa **«Más información»**.
2. Pulsa el botón **«Ejecutar de todas formas»**.
3. Si Windows pregunta «¿Permitir que esta aplicación haga cambios?», pulsa **Sí**.

A partir de ahí, ya podrás abrir RoyoFind con doble clic como siempre, sin avisos.
```

Texto insertado en `LEEME.txt` (literal):

```text
SI WINDOWS TE MUESTRA «Windows protegió tu PC»:
Es normal: Windows avisa así con los programas nuevos sin firma comercial (RoyoFind es gratis y su código está abierto en GitHub). No es un virus. Pulsa «Más información» → «Ejecutar de todas formas» (solo la primera vez) y luego «Sí» si pregunta por permisos. Después abre con doble clic en busca.exe como siempre.
```

### 10.3 Intento de captura del aviso real: **no se obtuvo** (no se fabricó ninguna imagen)

Intento acotado dentro del presupuesto de la misión. **Resultado: el aviso de SmartScreen no apareció en esta máquina de desarrollo**, por lo que **no existe `docs/img/windows-aviso-smartscreen.png`**, el README no incrusta ninguna imagen en el apartado nuevo y se deja solo el texto. No se ha generado, editado ni simulado ninguna captura.

Qué se hizo, en orden:

| Paso | Resultado |
| --- | --- |
| `gh release download v1.0.0 --repo RoyoTech/RoyoFind --pattern RoyoFind-v1.0.0-win64.zip --dir <temporal>` (temporal ignorado por git dentro de `dist\`) | exit 0; zip del release descargado (2.801.502 bytes, el asset anterior a esta sesión) |
| Comprobación de la marca MOTW (`Get-Item -Stream *`) sobre el zip descargado y sobre `busca.exe` ya extraído | **sin** flujo `Zone.Identifier`: la descarga con `gh` no escribe MOTW (solo la escriben navegadores/BITS) |
| Reproducción de la condición real de un navegador: flujo `Zone.Identifier` estándar en `busca.exe` con `[ZoneTransfer]`, `ZoneId=3`, `HostUrl=https://github.com/RoyoTech/RoyoFind/releases/download/v1.0.0/RoyoFind-v1.0.0-win64.zip` | escrito y releído OK |
| Lanzamiento 1: `Start-Process busca.exe` (ShellExecute) con entorno aislado y sondeo de ventanas nuevas durante 25–30 s (proceso, clase, título, tamaño) | la ventana `[RoyoFind]` (clase `Window Class`, 992×718) aparece directamente desde `busca.exe`; **ningún** diálogo de SmartScreen (sin proceso ni clase de diálogo azul, sin título «protegió»/«protected») |
| Lanzamiento 2 (equivalente al doble clic): `explorer.exe "<ruta>\busca.exe"` con el MOTW ya verificado y observación de 15 s | `busca.exe` arranca directamente (pid nuevo, ventana `RoyoFind`); `smartscreen.exe` en ejecución sin ventana ni diálogo; sin aviso azul |
| Estado de SmartScreen/Defender de la máquina | `WinDefend`, `wscsvc` y `smartscreen.exe` activos; valores `SmartScreenEnabled` vacíos (sin política forzada); sin eventos en `Microsoft-Windows-AppRep/Operational` (ese registro no existe en el equipo) |
| Cierre y limpieza | instancias de `busca` cerradas; temporal de descarga/extracción eliminado; sin cambios en el repositorio por este intento |

Interpretación honesta: en esta máquina la reputación/huella del binario ya se conoce (se compiló aquí y el propio owner ya lo ejecutó) o SmartScreen de este equipo no muestra el diálogo, así que el aviso **no es reproducible aquí**. No se ha podido obtener una captura real del diálogo azul; no se ha fabricado ninguna imagen. El apartado del README describe la pantalla únicamente con texto.

### 10.4 Paquete regenerado

`powershell -NoProfile -ExecutionPolicy Bypass -File scripts\package.ps1` sobre `main` = `01d45ee` (compilación release `cargo build --release --locked`, `Finished release profile [optimized] target(s) in 1.31s`). Exit 0; el propio script reextrae el zip y compara SHA256.

| Artefacto | Tamaño | SHA256 |
| --- | --- | --- |
| `RoyoFind-v1.0.0-win64.zip` (raíz del proyecto) | 2.801.708 bytes | `85591BB25150007F572D3477A2AC994F7477A405846A5453AF8B4741C5A9952A` |
| `busca.exe` (extraído del zip / `dist\RoyoFind-v1.0.0-win64\busca.exe`) | 6.135.808 bytes | `819D84D4F35FB4A59791FC5AC75CC1167CD09E441F1B83F75D76FF515DCDF6D8` (sin cambios: no se tocó código) |
| `LEEME.txt` (extraído del zip = raíz del repo) | 4.530 bytes | `E111415324EA279266F5F56852449BCF8FCA2372A1B0D36B21B534D906D1F893` (antes 4.144 B / `42F720F7…`) |

**Lista exacta de entradas del zip** (recomputada en esta sesión; 2 entradas en la raíz, sin carpetas):

```
entry: busca.exe  6135808 bytes
entry: LEEME.txt     4530 bytes
```

El `LEEME.txt` extraído del zip tiene el mismo SHA256 que el `LEEME.txt` versionado en la raíz (`E1114153…`): el paquete lleva ya el aviso de SmartScreen. El zip cambia de tamaño y hash respecto de la sesión anterior (2.801.502 B, `C3CA5542…`) porque cambia el contenido de `LEEME.txt` y porque `Compress-Archive` no es reproducible byte a byte.

**Smoke del `busca.exe` extraído del zip** en un directorio temporal aislado dentro de `dist\` (ignorado por git), con `ROYOFIND_LOCALAPPDATA`, `ROYOFIND_APPDATA` y `ROYOFIND_PERFIL` apuntando a ese temporal (**nunca el perfil real**):

| Comando | Exit | stdout | stderr |
| --- | --- | --- | --- |
| `busca.exe --version` | 0 | `RoyoFind 1.0.0 (busca)` | (vacío) |

El temporal del smoke se eliminó al terminar. Nota: durante el intento de captura (10.3), el lanzamiento vía `explorer.exe` hereda el entorno del Explorador y la aplicación escribió en el directorio de datos real del equipo (`%LOCALAPPDATA%\RoyoFind`, preexistente en la máquina desde antes de esta sesión); no afecta al repositorio ni al paquete.

### 10.5 Release v1.0.0 actualizado

| Comando | Resultado |
| --- | --- |
| `gh release upload v1.0.0 RoyoFind-v1.0.0-win64.zip --repo RoyoTech/RoyoFind --clobber` | exit 0 |
| `gh release edit v1.0.0 --repo RoyoTech/RoyoFind --notes-file <archivo de notas>` | exit 0; cuerpo previo recuperado con `gh release view --json body` y conservado íntegro |
| `gh release view v1.0.0 --repo RoyoTech/RoyoFind --json assets,body,url` | asset `RoyoFind-v1.0.0-win64.zip`, 2.801.708 bytes, `digest: sha256:85591bb25150007f572d3477a2ac994f7477a405846a5453af8b4741c5a9952a`; el cuerpo empieza por el aviso de SmartScreen y contiene el cuerpo anterior |

| Dato | Valor |
| --- | --- |
| Release (URL) | https://github.com/RoyoTech/RoyoFind/releases/tag/v1.0.0 |
| Asset (descarga directa) | https://github.com/RoyoTech/RoyoFind/releases/download/v1.0.0/RoyoFind-v1.0.0-win64.zip |
| Asset — id / creado | `RA_kwDOWdZKSc43AcE8` / 2026-12-22T17:10:32Z |
| SHA256 del zip local | `85591BB25150007F572D3477A2AC994F7477A405846A5453AF8B4741C5A9952A` |
| Digest del asset (API de GitHub) | `sha256:85591bb25150007f572d3477a2ac994f7477a405846a5453af8b4741c5a9952a` — **coincide** con el SHA256 del zip local |
| Tamaño local / tamaño del asset | 2.801.708 / 2.801.708 bytes — **coincide** |

### 10.6 Verificación y commit de evidencia

| Comando | Resultado |
| --- | --- |
| `scripts\verify.cmd fmt --check` | OK, exit 0 (sin diferencias) |
| `scripts\verify.cmd clippy --all-targets -- -D warnings` | OK, exit 0, 0 avisos (`Finished dev profile [unoptimized + debuginfo] target(s) in 0.77s`) |
| `scripts\verify.cmd test` | OK, exit 0: **37 tests, 0 fallos** (29 unitarios + 1 bench + 4 CLI + 3 watcher) |

- Commit de evidencia en `main`: `docs: explicar el aviso de Windows SmartScreen al primer arranque` (solo `README.md`, `LEEME.txt` y `docs/entrega-final-v1.md`; no hay `docs/img/windows-aviso-smartscreen.png` porque la captura no se obtuvo). Sin atribución de IA y sin cambios funcionales de código. Padre: `01d45ee3166ad5cce6aeeb794594ffc272977e9c`.
- El SHA del propio commit de evidencia no puede escribirse dentro de sí mismo; se informa en la evidencia de la misión (`submit_build`) y en `git log --oneline -2 origin/main`.
- `git push origin main` → `origin/main` actualizado; árbol limpio salvo los artefactos ignorados (`/RoyoFind-v*-win64.zip`, `/dist/`, `/target/`).
- `RoyoFind-v1.0.0-win64.zip` en la raíz del proyecto es el nuevo (SHA256 `85591BB2…`, 2.801.708 bytes), el mismo que el asset publicado.

### 10.7 Barrido de sanitización de los archivos tocados

| Comprobación | Resultado |
| --- | --- |
| Rutas de perfil de usuario (prefijo de disco seguido de la carpeta de usuarios, con barra o contrabarra) en `README.md`, `LEEME.txt` y `docs/entrega-final-v1.md` | 0 coincidencias |
| Nombre de usuario local del equipo de desarrollo | 0 coincidencias |
| Rutas absolutas con prefijo de disco fuera de las URL `https://` | 0 coincidencias |
| Credenciales reales (tokens de GitHub con valor, claves de nube con valor, bloques de clave privada, asignaciones de credenciales con valor) | 0 coincidencias |
| Correos electrónicos | 0 coincidencias |
| URL públicas (`github.com/RoyoTech/RoyoFind/...`) | Correctas y esperadas (enlace de descarga y `HostUrl` documentado) |

Nota: la búsqueda literal de los nombres genéricos de patrón (`token`, `secret`, `password`, `api_key`, `bearer`, `ghp_`/`gho_`/`ghs_`/`github_pat_`/`AKIA`) solo devuelve las filas de la tabla 8.4 y la nota del apartado 9.4 (más esta nota), que los enumeran como texto de la comprobación; no hay ningún valor asociado ni ninguna credencial real en los tres archivos. Las URL públicas de GitHub (`https://github.com/RoyoTech/RoyoFind/...`) son correctas y esperadas.
