---
id: TASK-479
title: Delimitar los comandos válidos dentro de un lote
status: In Progress
assignee: []
created_date: '2026-12-26T09:50:15Z'
updated_date: '2026-12-26T10:48:13Z'
labels:
  - deuda-tecnica
  - r9-mantenibilidad
  - area:rust
  - clase:task
  - oleada:r9-mantenibilidad
dependencies: []
priority: medium
type: task
ordinal: 479000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R9-K · TASK-4, TASK-375. processor.rs y transaction_bridge.rs. Caracterización inicial de operaciones con recursos. No propagar un almacén a la simulación. Evidencia y alcance completo: paquete Bevy-2D-R9-mantenibilidad.zip, plan.md apartado K y anexos del area.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Contrastar operación suelta y agrupada para edición local, reemplazo con cuerpo y escritura de galería con almacén de prueba
- [ ] #2 Una simulación y un lote rechazado producen cero escrituras externas. Documentar combinaciones aceptadas y rechazo temprano para las demás
- [ ] #3 Mantener inversa, recuperación y causas tipadas de operaciones soportadas. Si la frontera actual es intencionada fijarla mediante pruebas
<!-- AC:END -->
