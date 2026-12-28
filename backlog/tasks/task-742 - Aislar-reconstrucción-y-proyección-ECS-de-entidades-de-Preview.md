---
id: TASK-742
title: Aislar reconstrucción y proyección ECS de entidades de Preview
status: To Do
assignee: []
created_date: '2026-12-28T21:49:05Z'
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
- [ ] #1 Proyección y spawn quedan detrás de seam existente, con ownership del World; orden y jerarquía se preservan.
- [ ] #2 Rebuild/dirty/hot reload no duplica entidades ni pierde IDs/overrides; comparar fixture con escena histórica.
- [ ] #3 Sin mover nuevamente 657 o duplicar InstanceProjection.
<!-- AC:END -->
