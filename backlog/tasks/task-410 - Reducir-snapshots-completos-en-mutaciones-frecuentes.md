---
id: TASK-410
title: Reducir snapshots completos en mutaciones frecuentes
status: In Progress
assignee: []
created_date: '2026-12-25T14:53:08Z'
updated_date: '2026-12-25T17:12:05Z'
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
- [ ] #1 Benchmark representativo identifica coste y consumidor.
- [ ] #2 Solo eliminar snapshots innecesarios si mejora medible; contratos externos intactos.
- [ ] #3 Undo, dirty y revisión preservados.
<!-- AC:END -->
