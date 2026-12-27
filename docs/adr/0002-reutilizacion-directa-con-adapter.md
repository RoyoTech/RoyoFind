# ADR-0002 — Reutilización directa de componentes de WinRust detrás de adapters

- **Estado:** aceptada · 2026-12-27
- **Contexto:** el owner autoriza expresamente reutilizar código de WinRust y terceros; la auditoría demostró que `common/src/extract.rs` + `content/*`, `mft*.rs`, `apps/*`, `shortcuts/*` y `journal.rs` resuelven mejor o ya resuelven necesidades del horizonte, con licencias MIT OR Apache-2.0.
- **Decisión:** reutilizar directamente esos componentes **dentro de adapters propios**, registrando procedencia en [`REUTILIZACION.md`](../REUTILIZACION.md), conservando avisos de licencia y añadiendo tests del contrato adaptado. La elección se basa en calidad, licencia y acoplamiento, nunca en autoría. No se incorpora el código de WinRust al núcleo ni a datasets de entrenamiento; se respeta el aviso de no entrenamiento del autor.
- **Evidencia:** prototipo de `winrust-common::extract::text` compilado con el toolchain de RoyoFind: 9/9 archivos sintéticos correctos (incluidos DOCX/XLSX/PPTX/PDF y corruptos), sin modificar WinRust ([`AUDITORIA-WINRUST.md`](../AUDITORIA-WINRUST.md) §5.2).
- **Alternativas consideradas:** reimplementar desde cero (duplica esfuerzo y riesgo, rechazada); depender de `winrust-common` como librería transversal (acopla todo el workspace y sus 15 idiomas, rechazada).
- **Consecuencias:** dependencias de crate permitidas y atribución obligatoria; cualquier adapter puede sustituirse por implementación propia sin cambiar el contrato de la capacidad.
- **Trazabilidad:** [`VISION.md`](../VISION.md) §5, [`REUTILIZACION.md`](../REUTILIZACION.md), ADR-0001.
