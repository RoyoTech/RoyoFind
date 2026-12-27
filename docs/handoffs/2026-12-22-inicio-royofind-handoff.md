# Handoff — RoyoFind: plan cerrado y misión 1 preparada

**Fecha:** 2026-12-22  
**Estado:** planificación cerrada; repo público inicializado; issue #1 autorizada (`status:ready`).  
**Reemplaza a:** ninguno (primer handoff del proyecto).  
**Nota (2026-12-27):** el mecanismo de ejecución de RoyoFind es **Issues de GitHub + Pull Requests + `scripts\verify.cmd`**; `pi-engineering-team` / `team_start` ya no se usan (ver aclaración del propietario).

---

## §1. Riesgo activo y verificación contra el sistema real

1. **Riesgo de privacidad:** el repositorio es público. No deben entrar en commits rutas reales, nombres de usuario, archivos personales, credenciales ni golden locales. Los fixtures de test son sintéticos y el golden real vive solo en la máquina del owner.
2. **Disco ajustado:** ~25 GB libres en `C:`. El índice de nombres debe quedar ≤ 200 MB para ~520k archivos; el contenido (F3) ≤ 2 GB configurable; limpiar `target/` al cerrar cada misión.
3. **Dependencia de PATH:** en Git Bash `rustc` no está en `PATH` por defecto. `scripts\verify.cmd` antepone `%USERPROFILE%\.cargo\bin`; usado por la política de verificación del proyecto.

**Comandos de re-verificación (ejecutar en la sesión nueva):**

```bash
gh repo view RoyoTech/RoyoFind --json name,url,visibility,defaultBranchRef
git -C "<ruta-local-del-repo>" status --short --branch
git -C "<ruta-local-del-repo>" log -1 --oneline
gh issue list --repo RoyoTech/RoyoFind --state open --json number,title,labels
scripts\verify.cmd
```

Valores esperados:
- Repo `RoyoTech/RoyoFind`, `visibility=PUBLIC`, rama por defecto `main`.
- Commit inicial con `docs/PLAN.md`, `docs/UI.md`, `docs/ui/mockup.png`, `AGENTS.md`, `Cargo.toml`, `src/main.rs`, `scripts/verify.cmd`, `.pi/engineering-team/config.json` y este handoff.
- Issue `#1` abierta con labels `status:ready` y `priority:high`.
- `scripts\verify.cmd` en verde (fmt, clippy, test) sobre el esqueleto mínimo.

**Detector de regresión:** si `scripts\verify.cmd` falla o el issue #1 pierde `status:ready`, no iniciar trabajo sin diagnosticar antes.

---

## §2. Trabajo realizado (verificado)

| Artefacto | Estado | Evidencia |
|---|---|---|
| Plan técnico rev. 3 | ✅ Versionado | `docs/PLAN.md` |
| Especificación de UI + mockup | ✅ Versionado | `docs/UI.md`, `docs/ui/mockup.png` |
| Instrucciones del proyecto | ✅ Versionado | `AGENTS.md` |
| Esqueleto Rust mínimo | ✅ Compila y pasa verificación | `Cargo.toml`, `src/main.rs`, `scripts/verify.cmd` |
| Política de verificación del proyecto | ✅ Versionada | `scripts\verify.cmd` (fmt, clippy, test) |
| Issue #1 de demanda | ✅ Creada y autorizada | GitHub `RoyoTech/RoyoFind#1`, labels `status:ready`, `priority:high` |
| Repo público | ✅ Creado y pusheado | `https://github.com/RoyoTech/RoyoFind` |

**Verificado contra el sistema real:** toolchain Rust 1.97.1 MSVC + VS 2022 BuildTools compilando un hello-world; conteo de archivos y golden local medidos en el equipo del owner (perfil sin AppData ~360k + proyectos ~162k ≈ 520k; 37 PDF por nombre; 25 hits de contenido contra `pdftotext`+`rg`); `verify.cmd` ejecutado sobre el esqueleto.

**No aplicado todavía:** motor de nombres, CLI, watcher, GUI, búsqueda de contenido (todo eso corresponde a la fase F3 de la hoja de ruta).

---

## §3. Decisiones del owner ya tomadas

1. Proyecto público en GitHub (`RoyoTech/RoyoFind`).
2. Enfoque en utilidad para compañeros con conocimientos básicos: GUI sin consola, español, primera ejecución desatendida.
3. MVP inicial = F0–F2 (nombres + CLI + watcher + GUI mínima); búsqueda en contenido = misión posterior (F3).
4. Sin VPS: runtime real = PC Windows; el `.exe` MSVC se prueba contra `C:` real.
5. Índice local únicamente; sin red, sin telemetría, sin administrador.

**Pendiente de decisión del owner (no bloquea la misión 1):**
- Presupuesto USD de la misión (definido por el owner al abrir el Issue).
- Si se quiere autostart con Windows / bandeja del sistema (hoy fuera del MVP).
- Momento de abrir el issue #2 de contenido (F3) tras aceptar el #1.

---

## §4. Cómo continuar en la sesión nueva

1. Clonar/abrir la raíz local del repo `RoyoFind` (de GitHub si hace falta) y verificar §1.
2. Confirmar que existe la issue #1 abierta con `status:ready` y `priority:high` en `https://github.com/RoyoTech/RoyoFind/issues`.
3. Crear una rama desde `main`, implementar el cambio y ejecutar `scripts\verify.cmd` (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`).
4. Abrir un Pull Request contra `main` con los criterios de aceptación del Issue y la evidencia de verificación. Tras la revisión y QA, fusionar el PR.
5. Al aceptar la entrega, comprobar en la máquina del owner el golden local manual (37 PDF / golden de contenido cuando aplique) y el arranque real de `busca.exe` contra `C:`.
6. Después del #1, abrir el issue de F3 (contenido) con sus propios criterios de aceptación y repetir el ciclo.

**Comandos útiles de la sesión nueva:**

```text
gh issue list --repo RoyoTech/RoyoFind --state open
gh pr view <numero>
scripts\verify.cmd
cargo build --release
```

---

## §5. Sugerencias para la sesión nueva

- Skills sugeridas: `pareto-engineering` (alcance mínimo verificable), `planifica-ejecuta-verifica` (ciclo plan → ejecución → verificación), `spec-driven-dev` si el Diseñador necesita formalizar la spec.
- No reabrir el plan rev. 3 salvo hallazgo real; si cambia una decisión, enmendar `docs/PLAN.md` y reautorizar el issue con `team_issue_refresh`.
- Cuidar el presupuesto de disco: no dejar `target/` gigante al cerrar; compilar release solo cuando haga falta.

---

## §6. Resumen para el owner

- El proyecto está listo en GitHub con plan, UI, mockup, esqueleto y verificación automatizada.
- La issue #1 está creada, redactada con 10 criterios de aceptación y autorizada.
- La próxima sesión continúa abriendo un Pull Request contra `main` con verificación verde.
