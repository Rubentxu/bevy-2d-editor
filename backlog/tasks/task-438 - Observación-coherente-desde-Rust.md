---
id: TASK-438
title: Observación coherente desde Rust
status: Done
assignee: []
created_date: '2026-12-25T21:08:33Z'
updated_date: '2026-12-25T21:50:33Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:observation
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: high
type: task
ordinal: 438000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Snapshot y token en una misma lectura del propietario, con compatibilidad legacy.
Reserva: observation
Referencias: frontend/src/services/EditorGateway.ts; crates/editor-model/src/scene_focus.rs
Antecedentes: TASK-428
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Par coherente incluso ante reentrada y recarga
- [x] #2 Preservar contratos Gateway y WASM, fallback explícito
- [x] #3 Medir llamadas y latencia, prueba Node y navegador focal
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: scene_focus 27/27 sobre aee73e0 (worker: SCENE-OBSERVATION 101 aserciones, tsc 0, specs task438+428 4+4 en puerto propio). SceneFocus::observe() da snapshot+token de una misma lectura &self; export WASM aditivo get_scene_observation con serializacion unica; Gateway lo intenta primero (3 llamadas->1 medidas) con fallback explicito al bracket TASK-428. Contratos legacy intactos. Gate PipelineK completo no ejecutado: declarado (equivalentes por componente en verde).
<!-- SECTION:FINAL_SUMMARY:END -->
