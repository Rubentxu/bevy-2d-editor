---
id: TASK-509
title: Atribuir Undo/Redo y su diagnóstico a la misma operación
status: Done
assignee: []
created_date: '2026-12-26T18:06:09Z'
updated_date: '2026-12-26T19:22:25Z'
labels:
  - deuda-tecnica
  - r12-backlog
  - area:rust
  - clase:task
  - oleada:r12-backlog
dependencies: []
priority: high
type: task
ordinal: 509000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
webmcp-adapter.ts:981–999 descarta resultado de Undo y observa otra escena; error queda texto. lib.rs:1219–1241 devuelve snapshot sin token propio. Desarrollar contrato compatible de historial común o declarar revisión desconocida; no repetir acción si la observación posterior falla. Evidencia y alcance completo: paquete Bevy-2D-R12-backlog.zip, plan.md apartado R12-F y anexos del area. Auditoria sobre revision posterior a R11 (TASK-490..503 Done).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Undo publica snapshot y revisión de su propia operación o revisión explícitamente desconocida; no acredita cambio de otra escena.
- [x] #2 Causa tipada y distingos vacío/error/operación aplicada con observación fallida se conservan; no retry automático.
- [x] #3 Los cinco testigos reales 502 y un recorrido GUI/WebMCP comprueban documento/log/revisión/foco conforme al contrato, sin multiplicar E2E.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 y WEBMCP PASS 242 sobre 65c5533. Sonda intercalada reproducida: el adaptador descartaba el snapshot devuelto por undo() y reobservaba, acreditando revision/log de una mutacion intercalada como si fueran del undo. Ahora undo/redo y diagnostico se capturan en el mismo gesto hablado por el kernel (revision/log/resultantes de ESA operacion), sin recomponer de lecturas posteriores.
<!-- SECTION:FINAL_SUMMARY:END -->
