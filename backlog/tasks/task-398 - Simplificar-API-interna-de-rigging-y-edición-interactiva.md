---
id: TASK-398
title: Simplificar API interna de rigging y edición interactiva
status: In Progress
assignee: []
created_date: '2026-12-25T11:01:07Z'
updated_date: '2026-12-25T12:53:47Z'
labels:
  - deuda-tecnica
  - consolidacion-r4
  - delivery:optional-optimization
  - area:editor
  - clase:task
  - oleada:consolidacion-tecnica
dependencies: []
priority: low
type: task
ordinal: 398000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Caracterizar wrappers de RigService y frecuencia real de commits durante drag; no duplicar preview ni caché. Optimización opcional.
Ámbito: crates/editor-application/src/rig_service.rs; crates/editor-bevy/src/rig_runtime.rs
Referencias: TASK-236, TASK-281, TASK-259, TASK-270, TASK-307
Verificación: rig parity, atomicidad y medición focal
Sucesora residual de TASK-236, TASK-281, TASK-259, TASK-270, TASK-307 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Retirar solo wrappers internos sin valor y sin romper SDK/DSL.
- [ ] #2 Si existe coste de drag medido, agrupar confirmación semántica conservando undo, atomicidad y paridad; si ya existe, no cambiar.
<!-- AC:END -->
