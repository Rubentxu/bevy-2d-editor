---
id: TASK-441
title: Consolidar invariantes de SceneFocus
status: In Progress
assignee: []
created_date: '2026-12-25T21:08:57Z'
updated_date: '2026-12-25T21:50:34Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:observation
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: medium
type: task
ordinal: 441000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Compartir confirmación de apply y apply_recorded; migrar un consumidor real de doc_mut.
Reserva: observation
Referencias: crates/editor-model/src/scene_focus.rs
Antecedentes: TASK-405, TASK-428
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Registro dirty revisión y resultado coordinados
- [ ] #2 Preservar errores e inversas y caracterizar mutación parcial
- [ ] #3 Retirar acceso residual solo si no tiene consumidores legítimos
<!-- AC:END -->
