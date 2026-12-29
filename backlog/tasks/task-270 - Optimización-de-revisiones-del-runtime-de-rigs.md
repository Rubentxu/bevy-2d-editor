---
id: TASK-270
title: Optimización de revisiones del runtime de rigs
status: Done
assignee: []
created_date: '2026-12-24T13:55:37Z'
updated_date: '2026-12-25T09:19:28Z'
labels:
  - agent-first
  - creative-composition
  - functional-consolidation
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 270000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Medir el coste de recalcular la revisión del agregado completo en cada sync del runtime incremental y, solo si los datos lo justifican, detectar cambios vía las revisiones del OperationLog reservando el hash completo para fronteras de persistencia/verificación. Anclas: crates/editor-bevy/src/rig_runtime.rs (sync_rig_studio). Sucesora: TASK-259, TASK-260 (Done, no reabrir). Reutilizar core, Bevy y servicios existentes; sin motores, registros ni SDK paralelos; PipelineK local, sin GitHub Actions. Livingstone aplazado. [Creada desde la auditoría técnica Creative Composition (2026-12-24, commit 5dfe6ee); reconciliada vía CLI oficial contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Medición antes/después con método declarado del coste de sync en cada frame al crecer el número de rigs.
- [x] #2 Si se optimiza: equivalencia total con el comportamiento actual (último-estado-válido y paridad headless/preview intactos); si no, baseline registrado sin cambio.
<!-- AC:END -->
