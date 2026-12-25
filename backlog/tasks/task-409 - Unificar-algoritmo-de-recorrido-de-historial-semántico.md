---
id: TASK-409
title: Unificar algoritmo de recorrido de historial semántico
status: Done
assignee: []
created_date: '2026-12-25T14:52:58Z'
updated_date: '2026-12-25T16:19:59Z'
labels:
  - deuda-tecnica
  - consolidacion-r5
  - area:history
  - clase:task
  - oleada:deuda-r5
dependencies: []
priority: medium
type: task
ordinal: 409000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
DT-01: eliminar simetría duplicada mediante dirección tipada; conservar API expresiva.
Reserva: HISTORY
Referencias: crates/editor-application/src/changeset_service.rs
Antecedentes: TASK-264, TASK-375
Verificación: Cohorte historial y contratos
Sucesora residual de TASK-264, TASK-375 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Undo y Redo comparten algoritmo de agrupación y validación.
- [x] #2 Mismos errores, revisiones y receipts; no Strategy innecesario.
- [x] #3 Pruebas de grupos, conflictos y Gallery verdes.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: changeset_service 9/9, undo_redo 7/7 y gallery 6/6 sobre 0792a50. undo/redo comparten traverse_history_group con HistoryDirection tipada; wrappers de una linea conservan API; journal provisional de TASK-408 intacto en sus cuerpos. Mismos errores/revisiones/receipts; test nuevo de divergencia en redo.
<!-- SECTION:FINAL_SUMMARY:END -->
