# ADR-0003 — Elevación delimitada y reversión obligatoria

- **Estado:** aceptada · 2026-12-27
- **Contexto:** RoyoFind debe poder ofrecer capacidades de productividad que en otros productos exigen modificar Windows (atajos, associationes, shell, USN de volumen, $MFT crudo), sin perder su identidad de «sin administrador por defecto».
- **Decisión:**
  1. Toda capacidad que funcione sin elevación **funciona sin elevación** y no instala servicios ni tareas SYSTEM.
  2. Toda capacidad que modifique Windows es opt-in, declara su necesidad en el Issue y registra el valor anterior **antes** del cambio en un journal de usuario reversible, con comando de restauración y test que verifica el roundtrip.
  3. El acceso crudo a `$MFT` o al USN de volumen con admin se aísla en un módulo explícitamente activado; el núcleo usa siempre alternativas sin privilegios (`FindFirstFileExW`, `FSCTL_READ_UNPRIVILEGED_USN_JOURNAL` opcional con fallback).
  4. Nunca se desactivan WSearch, Explorer ni servicios de Windows para «mejorar» RoyoFind.
- **Alternativas consideradas:** adoptar el modelo `plugin-launcher` + tareas SYSTEM de WinRust (rechazada: rompe invariantes 7 y 9, requiere admin y modifica servicios).
- **Consecuencias:** algunas capacidades serán más lentas que su equivalente SYSTEM/NTFS, a cambio de autonomía, privacidad, ausencia de installing y reversión verificable.
- **Trazabilidad:** [`VISION.md`](../VISION.md) §3.4-3.5, [`AGENTS.md`](../../AGENTS.md), Issues F4/F5/F6.
