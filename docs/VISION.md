# RoyoFind — Visión estratégica integral (rev. 1, 2026-12-27)

**Estado:** visión aprobada por el owner; sustituye el horizonte «solo buscador» de [`docs/PLAN.md`](PLAN.md) rev. 3 sin invalidar sus invariantes.  
**Continuidad:** RoyoFind v1.0.0 (índice de nombres, CLI, watcher y GUI) es la base verificada sobre la que se construye esta evolución.  
**Fuentes:** auditoría comparativa ([`docs/AUDITORIA-WINRUST.md`](AUDITORIA-WINRUST.md)), hoja de ruta ([`docs/HOJA-DE-RUTA.md`](HOJA-DE-RUTA.md)), registro de reutilización ([`docs/REUTILIZACION.md`](REUTILIZACION.md)) y ADRs en [`docs/adr/`](adr/).

---

## 1. Intención

Evolucionar RoyoFind desde un buscador local de archivos hacia **una alternativa integral, modular y competitiva frente a WinRust en Windows, desarrollada en Rust**, conservando identidad propia: privacidad, autonomía, corrección, estabilidad y experiencia de usuario para personas sin conocimientos técnicos.

No se trata de reproducir WinRust. Se trata de **aprovechar su ingeniería demostrada donde sea superior, superar sus limitaciones y no duplicar esfuerzo**, manteniendo cada componente sustituible y activable por separado.

## 2. Horizonte del producto

Capabilities objetivo, todas opcionales e independientes:

| Capacidad | Principio de activación | Estado v1.0.0 |
|---|---|---|
| Búsqueda instantánea de archivos y carpetas | Núcleo, siempre disponible | ✅ Implementada |
| Búsqueda avanzada en contenido documental | Módulo activable (`--texto` / pestaña) | ⏳ F3 en hoja de ruta |
| Lanzador rápido de aplicaciones y documentos | Módulo activable, atajo global opcional | ⏳ Catálogo AppsFolder ausente |
| Despliegue inmediato por atajos globales | Registro de atajos configurable y reversible | ⏳ Por construir |
| Menú de Inicio personalizado | Opt-in, nunca desplaza al de Windows sin confirmación | ⏳ Por evaluar |
| Barra de tareas y accesos rápidos | Opt-in, con reversión registrada | ⏳ Por evaluar |
| Explorador de archivos | Opt-in, convive con Explorer por defecto | ⏳ Por evaluar |
| Administración y monitorización de procesos | Solo lectura por defecto; acciones con confirmación | ⏳ Por evaluar |
| Análisis, gestión y limpieza de almacenamiento | Solo lectura por defecto; borrar siempre con confirmación | ⏳ Por evaluar |
| Configuración y personalización | Integrada, sin terminal obligatoria | ⏳ Parcial (`config.toml`) |

El orden y las puertas de entrada están en [`HOJA-DE-RUTA.md`](HOJA-DE-RUTA.md). **El orden no es una obligación rígida**: cada capacidad se gobierna por su Issue y su evidencia.

## 3. Principios rectores (marco canónico)

El marco doctrinal completo está registrado en [`docs/PRINCIPIOS.md`](PRINCIPIOS.md) y se aplica transversalmente, **sin convertirlo artificialmente en módulos de software ni introducir burocracia**:

- **II — Ingeniería de Intención:** el propietario establece propósito, fundamentos, restricciones y resultados esperados; el constructor resuelve la ingeniería con autonomía y la evidencia demuestra el resultado.
- **POI — Prompting Orientado a la Intención:** toda delegación (Issue, ADR, prompt de misión) comunica propósito, contexto, fundamentos, restricciones y resultados esperados, dejando libre el procedimiento técnico.
- **DOI — Delegación Orientada a la Intención:** la autonomía técnica se ejerce dentro del ámbito de autoridad concedido; no autoriza a redefinir unilateralmente el propósito ni a ampliar la autoridad.
- **ACA — Arquitectura de Capacidades Adaptativas:** capacidades independientes, agnósticas de tecnología, componibles, reutilizables, evolutivas y sustituibles, con contratos e interfaces bien definidos, independencia tecnológica con criterio de ingeniería (sin abstracciones innecesarias) y reversibilidad cuando corresponda. Permite incorporar componentes de terceros, incluso módulos completos, preservando la coherencia, autonomía y evolución del sistema.

Reglas verificables derivadas para RoyoFind:

1. **Agnosticismo tecnológico con Rust como fundamento.** Cada librería o componente incorporado justifica su elección con evidencia (benchmark, prueba de integración, licencia, coste de mantenimiento). Rust es el núcleo; ningún componente exige un runtime ajeno (.NET, Electron, scripts persistentes).
2. **Capacidades ACA con contratos estrechos.** Un módulo debe poder activarse, desactivarse, sustituirse o eliminarse sin reconstruir el sistema completo. Las interfaces entre motores, índices, vistas e integraciones son contratos explícitos, nunca referencias cruzadas a globals ni a `winrust-common` como dependencia estructural del núcleo. La autoría propia no es ventaja; la calidad, sí.
3. **Separación intención/mecanismo e interfaz/implementación.** La consulta, el permiso y la política de privacidad se expresan independientemente del motor que los ejecuta; la UI no contiene lógica de indexado ni de integración con Windows. Toda decisión de arquitectura queda registrada en un ADR y trazada a un Issue.
4. **Reversión obligatoria.** Toda integración que modifique Windows (atajos, associationes, servicios, tareas, registro, shell) registra el valor anterior **antes** de cambiarlo y ofrece desinstalación/restauración verificable, conforme al patrón de `common/src/journal.rs` de WinRust, adaptado al perfil del usuario sin elevación siempre que sea posible.
5. **Sin administrador por defecto.** Las capacidades que puedan operar sin elevación operan sin elevación. Si una capacidad requiere elevación (p. ej. USN de volumen completo), se aísla en un módulo explícitamente opt-in, se justifica en su Issue y nunca se activa por sorpresa ni se desactivan servicios de Windows.
6. **Privacidad y localidad.** Sin red, sin telemetría, sin cuentas. Exclusiones aplicadas en origen; el índice no debe contener datos de carpetas excluidas. Placeholders cloud nunca se hidratan.
7. **Integridad antes que velocidad ciega.** CRC + validación estructural, escritura atómica, snapshot inmutable, recuperación ante corrupción y distinción explícita entre «sin texto», «ilegible» y «error de extracción».

### Invariantes heredadas que permanecen

Las 10 invariantes de [`AGENTS.md`](../AGENTS.md) siguen vigentes. La visión integral **no autoriza** a romperlas: en particular, el núcleo `busca` sigue siendo local, sin administrador y sin modificar servicios de Windows. Las capacidades que requieran integración con el shell viven en módulos opcionales con contrato de reversión.

## 4. Arquitectura modular objetivo (límites ACA)

```
royofind-core (sin admin, sin UI, sin red)
 ├─ index/        formato names.idx / delta, CRC, validación, publicación atómica   [INVARIANTE]
 ├─ walk/ + watch/ descubrimiento y frescura; USN unprivileged como acelerador opcional
 ├─ query/ + search/ parser, filtros, ranking, top-K
 ├─ platform/     WTF-8, plegado NFKD, Win32, NO_RECALL
 └─ content/      contrato de extracción + snippets + manifest  (módulo F3)

royofind-extract (proceso aislado, timeout, sin estado)
 └─ adaptador sobre winrust-common::extract + fallback; 3 estados de resultado

royofind-ipc (opcional, nivel usuario)
 └─ daemon residente sin elevación, named pipe, watchdog; CLI/GUI son clientes

módulos de productividad (cada uno crate/binario independiente, activable por separado)
 ├─ launcher / apps (catálogo AppsFolder + Start Menu + historial)
 ├─ hotkeys       (RegisterHotKey + store configurable + broadcast)
 ├─ start / bar / explorer / taskmgr / storage / settings
 └─ integration/  registro de cambios reversibles (journal own, sin SYSTEM por defecto)
```

**Regla de dependencias:** `royofind-core` no depende de ningún módulo de productividad ni de `winrust-common`. Los módulos opcionales dependen de `royofind-core` a través de contratos públicos; el código reutilizado de WinRust entra **aislado en adapters** con atribución en [`REUTILIZACION.md`](REUTILIZACION.md), nunca propagado al núcleo.

## 5. Política de reutilización directa

El owner autoriza expresamente reutilizar código, módulos, bibliotecas, algoritmos y componentes de WinRust y de terceros cuando calidad, compatibilidad y licencia lo permitan. La política operativa es:

- **Reutilizar directamente** si el componente es autocontenido, permisivo (MIT/Apache-2.0/Zlib), probado y cubre una necesidad real: `common/src/extract.rs` + `extract/worksheet.rs`, `common/src/content/*` (bloom, stamp, cache), `common/src/mft*.rs`, `common/src/apps/*`, `common/src/shortcuts/*`, `common/src/journal.rs`, `common/src/search/rules.rs`.
- **Adaptar con contrato propio** si tiene acoplamientos al shell o a la cuenta SYSTEM: `ntfs.rs`/`links.rs` (USN solo *unprivileged*), `common/src/search/mod.rs` (pipe de usuario), `src/install/*` (reversión sin elevación).
- **No incorporar** si contradice la identidad de RoyoFind o introduce dependencias rígidas: shell replacement, installer único, tareas SYSTEM, desactivación de WSearch/Explorer, mods/rhai, store, 15 idiomas, GUI Win32/Direct2D acoplada a topbar.
- **Trazabilidad:** cada reutilización se registra en [`REUTILIZACION.md`](REUTILIZACION.md) con archivo de origen, licencia, copyright, adaptaciones y tests que la cubren. Se conservan avisos de licencia y atribuciones.
- **Respeto a la voluntad del autor:** se tiene constancia de `ANTHROPIC-AI-TRAINING-REFUSAL.md` en WinRust. La reutilización autorizada por el owner se limita a código y documentación bajo licencias permisivas con atribución; **no se incorporan materiales del proyecto a conjuntos de entrenamiento** ni se copian sin licencia TEXTOS/avisos de terceros.

## 6. Gobernanza

- **Issues de GitHub son la fuente de verdad** de todo trabajo; cada evolución tiene Issue con criterios de aceptación verificables, dependencias, riesgo y plan de reversión.
- **Pull Requests** como mecanismo de entrega, con `scripts\verify.cmd` (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`) en verde y **QA independiente** antes de cerrar.
- **ADRs** para decisiones arquitectónicas y reconsideraciones del plan anterior.
- **Comparación competitiva periódica** frente a WinRust y alternativas, en condiciones equivalentes, distinguiendo cifras medidas de estimaciones (`docs/bench/`).

## 7. Reconsideraciones frente al plan rev. 3

| Decisión rev. 3 | Revisión bajo la nueva visión | Motivo |
|---|---|---|
| «No-objetivos v1: MFT/USN Journal en crudo» | **Matizado:** USN *unprivileged* y MFT de solo lectura pasan a F4-opcional con evidencia; USN de volumen con admin sigue fuera del núcleo | Nuevo horizonte de almacenamiento y frescura, sin romper «sin admin» |
| «F3: `pdf-extract` + `catch_unwind` en proceso» | **Sustituido:** extracción en proceso hijo con timeout + reutilización del extractor de WinRust con adaptador | Evidencia empírica y aislamiento frente a documentos dañados (`AUDITORIA-WINRUST.md` §5) |
| «F3: solo PDF/TXT/MD/DOCX» | **Ampliado:** TXT/UTF-16/ANSI, DOCX/XLSX/PPTX, PDF/Office legado, con manifest robusto | Reutilización directa disponible y validada |
| «F4: solo con necesidad demostrada» | **Conservado como regla**, pero ahora alcanza también launcher, hotkeys y almacenamiento | Priorización por evidencia, no por lista de deseos |
| «Un solo binario `busca`» | **Evoluciona a workspace modular** manteniendo `busca.exe` como núcleo portable | ACA: activación independiente sin reconstruir el núcleo |
