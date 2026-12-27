# ADR-0004 — Formato de índice v2 diferido hasta evidencia

- **Estado:** propuesta condicionada · 2026-12-27
- **Contexto:** en igualdad de condiciones (1.499.999 nombres `Some_File_Name_{i}.dat`), `names.idx` ocupa 155 MB y tarda 691,5 ms en serializarse frente a 53 MB / 51,2 ms del snapshot de WinRust, por duplicar la ruta completa (original WTF-8 + plegada UTF-8) y usar registros fijos de 48 B. Sin embargo, RoyoFind gana en consultas selectivas (8,28 ms vs 15,3–29,3 ms), CRC completo y plegado NFKD.
- **Decisión:** **no sustituir** `names.idx` por el formato de WinRust ni por Tantivy. Diferir un formato v2 hasta que F2/F3 aporten evidencia de que el tamaño o el arranque son el cuello de botella dominante. Si se acomete: conservar WTF-8 exacto, plegado NFKD, CRC de cabecera+cuerpo, validación estructural, publicación atómica y delta; estudiar nombre base + identificador de directorio o deduplicación de prefijos con bump de versión y migración automática.
- **Alternativas consideradas:** adoptar `RSIDX002` y `index.rs` de WinRust (rechazada: sin CRC, sin NFKD, `from_utf16_lossy`, exige FRN/MFT y cambia invariantes 1 y 2); comprimir el blob con zstd (a estudiar: reduce disco pero añade coste de arranque y dependencia).
- **Consecuencias:** el presupuesto de disco y RAM de v1 se mantiene dentro de las puertas AC-4/AC-14; se documenta la deuda técnica conocida y se mide en cada iteración.
- **Trazabilidad:** [`AUDITORIA-WINRUST.md`](../AUDITORIA-WINRUST.md) §5.1, [`HOJA-DE-RUTA.md`](../HOJA-DE-RUTA.md) F5.
