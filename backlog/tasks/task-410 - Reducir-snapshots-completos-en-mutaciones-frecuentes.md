---
id: TASK-410
title: Reducir snapshots completos en mutaciones frecuentes
status: Done
assignee: []
created_date: '2026-12-25T14:53:08Z'
updated_date: '2026-12-25T17:20:18Z'
labels:
  - deuda-tecnica
  - consolidacion-r5
  - area:session
  - delivery:optional-optimization
  - clase:task
  - oleada:deuda-r5
dependencies: []
priority: low
type: task
ordinal: 410000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Caracterizar consumidores y coste de clones; aprovechar RuntimeDelta y revisiones.
Reserva: SESSION
Referencias: crates/editor-model/src/scene_focus.rs, crates/editor-application/src/changeset_service.rs
Antecedentes: TASK-259, TASK-270, TASK-307, TASK-401
Verificación: Benchmark focal y tests de mutación
Sucesora residual de TASK-259, TASK-270, TASK-307, TASK-401 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Benchmark representativo identifica coste y consumidor.
- [x] #2 Solo eliminar snapshots innecesarios si mejora medible; contratos externos intactos.
- [x] #3 Undo, dirty y revisión preservados.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: changeset_service 11/11 y bench rapido 1/1 sobre 9069442. Medido (2000 entidades, grupo 48 ops): el clone por llamada de apply/undo unitario es contrato serializado y se conserva; el desperdicio real era 96 clones descartados por undo/redo de grupo -> undo_in_place/redo_in_place: 277ms->46ms y 268ms->45ms (x6). Resto de clones necesarios por atomicidad: conservados con causa. Bench reproducible commiteado.
<!-- SECTION:FINAL_SUMMARY:END -->
