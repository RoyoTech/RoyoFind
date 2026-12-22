# Entrega final RoyoFind v1.0.0

**Fecha de la sesión de entrega:** 2026-12-22 (16:13–16:18 UTC).
**Misión:** run-20261222-81c555c4 (solo entrega: merge, paquete, verificación y evidencia).
**Autorización:** expresa del owner (Ángel), «autorizado, hazlo tu», registrada en el enunciado de la misión. No se hizo ningún otro cambio en `main`.

Alcance: **sin cambios funcionales de código**. El único archivo nuevo versionado es este `docs/entrega-final-v1.md`. El producto (código, tests, `docs/qa-v1.md`, `docs/bench/v1.md`) ya fue construido y verificado en la misión run-20261222-8c4b3a7e y aceptado en el candidato `29e732284b2b830ca90b807b0e76483dc2a251cb`.

## 1. Merge del PR #4

| Dato | Valor |
| --- | --- |
| Repositorio | `RoyoTech/RoyoFind` |
| PR | #4 — «Entrega: MVP v1: buscador de archivos RoyoFind (índice de nombres, CLI, watcher y GUI mínima) — contrato consolidado rev. 4 (#3)» |
| Estado previo | `OPEN`, base `main`, head `29e732284b2b830ca90b807b0e76483dc2a251cb`, `mergeable: MERGEABLE` |
| Método | `gh pr merge 4 --repo RoyoTech/RoyoFind --merge` (**merge commit**, sin squash: conserva el commit candidato en la historia) |
| Estado posterior | `MERGED` (`mergedAt` 2026-12-22T16:13:27Z, `mergedBy` RoyoTech / Angel) |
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

### Copia en la raíz del checkout principal — NO ejecutada en esta sesión

La copia del zip a `C:/wordpress-lab/wp-content/proyectos/RoyoFind/RoyoFind-v1.0.0-win64.zip` **no se pudo ejecutar** desde esta sesión: el entorno del Builder bloquea cualquier escritura fuera del worktree autorizado (frontera de workspace/DOI), y la raíz del checkout principal queda fuera. Se comprobó además que allí no existe ningún `*.zip` actualmente.

Copia pendiente (comando para el owner o para la fábrica al cerrar):

```powershell
Copy-Item -Force `
  "C:\wordpress-lab\wp-content\proyectos\royofind\.pi\engineering-team\worktrees\run-20261222-81c555c4\RoyoFind-v1.0.0-win64.zip" `
  "C:\wordpress-lab\wp-content\proyectos\RoyoFind\RoyoFind-v1.0.0-win64.zip"
(Get-FileHash "C:\wordpress-lab\wp-content\proyectos\RoyoFind\RoyoFind-v1.0.0-win64.zip" -Algorithm SHA256).Hash
# debe devolver 46E6192C44770A06700B004B55048F8339F2DB924BE2D5B307458BE0EC14FC70
```

El artefacto está disponible en la raíz del worktree de esta misión (`RoyoFind-v1.0.0-win64.zip`, ignorado por git vía `/RoyoFind-v*-win64.zip`) y en el staging `dist\RoyoFind-v1.0.0-win64\`.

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

No ejecutado (no se marca como hecho):

- La **copia del zip a la raíz del checkout principal** `C:/wordpress-lab/wp-content/proyectos/RoyoFind/` (bloqueada por la frontera de workspace del Builder; comando indicado en la sección 4).
- El bench sintético grande de 500.000 registros y las mediciones de rendimiento con GUI visible.
- Cualquier prueba manual de GUI o en Windows limpio.
