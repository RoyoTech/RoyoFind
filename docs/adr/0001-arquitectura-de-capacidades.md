# ADR-0001 — Arquitectura de capacidades independientes (ACA)

- **Estado:** aceptada · 2026-12-27
- **Contexto:** RoyoFind v1.0.0 es un binario único con índice, motor, watcher y GUI. La visión integral añade contenido, lanzador, atajos, almacenamiento y utilidades. Incorporarlos en el binario único acoplaría capacidades con requisitos de privilegio y ciclo de vida distintos.
- **Decisión:** organizar el producto como `royofind-core` (sin admin, sin UI, sin red) + módulos opcionales con contratos estrechos. Cada capacidad puede activarse, desactivarse, sustituirse o eliminarse sin reconstruir el núcleo. El núcleo no depende de módulos de productividad ni de `winrust-common`.
- **Alternativas consideradas:** (a) monobinario con flags (rechazada: acopla privilegios y dependencias); (b) clonar la arquitectura de plugins de WinRust con instalador único (rechazada: rompe autonomía e identidad).
- **Consecuencias:** más estructura de workspace y contratos que mantener; a cambio, sustituibilidad, reversibilidad y evidencia aislada por capacidad. La independencia tecnológica se aplica con criterio: sin traits ni capas de abstracción donde un tipo concreto baste.
- **Trazabilidad:** [`VISION.md`](../VISION.md) §3-4, [`PRINCIPIOS.md`](../PRINCIPIOS.md), Issues de la hoja de ruta.
