---
id: TASK-398
title: Simplificar API interna de rigging y edición interactiva
status: Done
assignee: []
created_date: '2026-12-25T11:01:07Z'
updated_date: '2026-12-25T13:00:52Z'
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
- [x] #1 Retirar solo wrappers internos sin valor y sin romper SDK/DSL.
- [x] #2 Si existe coste de drag medido, agrupar confirmación semántica conservando undo, atomicidad y paridad; si ya existe, no cambiar.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: rig_parity 1/1 y rig_service 3/3 sobre c2d6971; 13 forwards + current_revision retirados (grep 0, censo de llamadores productivos = 0; tests migrados a apply_op). Drag: no existe gesto de arrastre en la GUI (click+Apply = commit semantico por accion); preview ya token-gated (TASK-307) y equality-guarded (TASK-270); SceneFocus exige revision por apply -> nada que agrupar, camino intacto por decision medida.
<!-- SECTION:FINAL_SUMMARY:END -->
