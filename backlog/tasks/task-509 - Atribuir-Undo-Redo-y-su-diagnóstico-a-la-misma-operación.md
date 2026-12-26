---
id: TASK-509
title: Atribuir Undo/Redo y su diagnóstico a la misma operación
status: In Progress
assignee: []
created_date: '2026-12-26T18:06:09Z'
updated_date: '2026-12-26T19:04:07Z'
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
- [ ] #1 Undo publica snapshot y revisión de su propia operación o revisión explícitamente desconocida; no acredita cambio de otra escena.
- [ ] #2 Causa tipada y distingos vacío/error/operación aplicada con observación fallida se conservan; no retry automático.
- [ ] #3 Los cinco testigos reales 502 y un recorrido GUI/WebMCP comprueban documento/log/revisión/foco conforme al contrato, sin multiplicar E2E.
<!-- AC:END -->
