---
id: TASK-438
title: Observación coherente desde Rust
status: In Progress
assignee: []
created_date: '2026-12-25T21:08:33Z'
updated_date: '2026-12-25T21:30:42Z'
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
- [ ] #1 Par coherente incluso ante reentrada y recarga
- [ ] #2 Preservar contratos Gateway y WASM, fallback explícito
- [ ] #3 Medir llamadas y latencia, prueba Node y navegador focal
<!-- AC:END -->
