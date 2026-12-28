---
id: TASK-742
title: Aislar reconstrucción y proyección ECS de entidades de Preview
status: Done
assignee: []
created_date: '2026-12-28T21:49:05Z'
updated_date: '2026-12-28T23:52:58Z'
labels:
  - r26
  - r26-b27
  - preview
dependencies:
  - TASK-738
priority: medium
ordinal: 742000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b27 · P1 · fuentes: R26-07
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Responsabilidad de materialización/spawn distinta de simulación y UI; conservar resolución de textura ya extraída.

Propietario funcional: preview. Alcance candidato: crates/editor-bevy/src/preview_runtime.rs, crates/editor-bevy/src/instance_projection.rs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-657, TASK-658, TASK-435.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/preview_runtime.rs#L2790
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/preview_runtime.rs#L2956
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/preview_runtime.rs#L3203

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Tests preview rebuild, instance projection, mundo Play/Player.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Proyección y spawn quedan detrás de seam existente, con ownership del World; orden y jerarquía se preservan.
- [x] #2 Rebuild/dirty/hot reload no duplica entidades ni pierde IDs/overrides; comparar fixture con escena histórica.
- [x] #3 Sin mover nuevamente 657 o duplicar InstanceProjection.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; integrada como 0d0aea2 (candidato 812083e de worktree aislado vía índice temporal; merge-tree limpio vs ebc38dc). Nuevo seam preview_rebuild.rs (rebuild_preview_world, spawn_entity/spawn_preview_entity, push_preview_inspector_state) con traslado verbatim verificado por diff; instance_projection.rs intacto. Evidencia: 83 tests verdes de los módulos de preview_runtime + proyección (71 previos + nuevos), check limpio de warnings nuevos. AC2 con nota: hot reload sin suite dedicada (NOT_RUN como selector); drenaje de invalidaciones cubierto por sprite_image_tests. NOT_RUN: PipelineK completo.
<!-- SECTION:FINAL_SUMMARY:END -->
