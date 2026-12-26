---
id: TASK-475
title: Alinear validación y aplicación de edición múltiple en Rust
status: In Progress
assignee: []
created_date: '2026-12-26T09:49:44Z'
updated_date: '2026-12-26T10:32:40Z'
labels:
  - deuda-tecnica
  - r9-mantenibilidad
  - area:rust
  - clase:task
  - oleada:r9-mantenibilidad
dependencies:
  - TASK-474
priority: medium
type: task
ordinal: 475000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R9-G · TASK-31, TASK-434. editor-bevy/src/processor.rs. Contrato de destinos prefiltrados de editor-model. Mantener la semántica de los comandos. Evidencia y alcance completo: paquete Bevy-2D-R9-mantenibilidad.zip, plan.md apartado G y anexos del area.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Validar y aplicar coinciden sobre un destino sin componente, un campo ausente y duplicados. Conservar causas e índices públicos
- [ ] #2 Eliminar el segundo barrido cuadrático tras validar y comparar con 1, 100 y 1000 destinos sin variar el orden
- [ ] #3 Separar rechazo previo de restauración tras escritura. Verificar documento, revisión, historial e inversa con valores divergentes
<!-- AC:END -->
