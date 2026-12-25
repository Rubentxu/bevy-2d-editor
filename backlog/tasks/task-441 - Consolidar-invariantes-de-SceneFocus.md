---
id: TASK-441
title: Consolidar invariantes de SceneFocus
status: Done
assignee: []
created_date: '2026-12-25T21:08:57Z'
updated_date: '2026-12-25T22:11:24Z'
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
- [x] #1 Registro dirty revisión y resultado coordinados
- [x] #2 Preservar errores e inversas y caracterizar mutación parcial
- [x] #3 Retirar acceso residual solo si no tiene consumidores legítimos
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: scene_focus 31/31 sobre 9a7bbde. confirm_applied unico (registro/dirty/revision/snapshot) detras de apply y apply_recorded con paridad fijada por test campo a campo; errores e inversas preservados. Mutacion parcial documentada y fijada: sin registro ni movimiento de dirty/revision, undo revierte la ultima entrada registrada (atomicidad = contrato del applier). Censo doc_mut: 3 consumidores vivos ninguno migrable sin cambiar semantica; acceso conservado y documentado.
<!-- SECTION:FINAL_SUMMARY:END -->
