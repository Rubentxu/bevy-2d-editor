---
id: TASK-272
title: Gallery como corpus de pruebas ejecutable
status: Done
assignee: []
created_date: '2026-12-24T13:55:53Z'
updated_date: '2026-12-25T09:19:29Z'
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
ordinal: 272000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Convertir cada entrada de la Composition Gallery en fixture ejecutable dentro de PipelineK (instanciar→preview→screenshot/estado esperado) sin reducir la cobertura actual ni crear un registro paralelo. Anclas: crates/editor-application/src/gallery.rs, tools/pipeline-inventory/. Sucesora: TASK-255, TASK-262 (Done, no reabrir). Reutilizar core, Bevy y servicios existentes; sin motores, registros ni SDK paralelos; PipelineK local, sin GitHub Actions. Livingstone aplazado. [Creada desde la auditoría técnica Creative Composition (2026-12-24, commit 5dfe6ee); reconciliada vía CLI oficial contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Al menos las entradas de galería existentes se ejecutan como tests del pipeline con coste medido dentro de presupuesto.
- [x] #2 Una entrada cuyo paquete vivo deriva deja de resolver en el corpus y lo declara, igual que en la galería.
<!-- AC:END -->
