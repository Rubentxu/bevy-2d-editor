---
id: TASK-265
title: Composición tipada de generadores
status: Done
assignee: []
created_date: '2026-12-24T13:54:58Z'
updated_date: '2026-12-25T09:19:28Z'
labels:
  - agent-first
  - creative-composition
  - functional-consolidation
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-263
priority: high
type: task
ordinal: 265000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evolucionar recetas/experimentos para que la salida de un paso sea entrada tipada del siguiente mediante referencias a artefactos (geometría→rig→movimiento), en lugar de secuencias independientes agrupadas. Anclas: crates/editor-application/src/experiments.rs (run_experiment), editor-model recipes. Sucesora: TASK-250 (Done, no reabrir). Reutilizar core, Bevy y servicios existentes; sin motores, registros ni SDK paralelos; PipelineK local, sin GitHub Actions. Livingstone aplazado. [Creada desde la auditoría técnica Creative Composition (2026-12-24, commit 5dfe6ee); reconciliada vía CLI oficial contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Una cadena de tres pasos donde cada uno consume la referencia tipada del anterior produce el resultado compuesto esperado; misma seed = mismo compuesto.
- [x] #2 Entrada incompatible entre pasos falla tipada antes de ejecutar; la base permanece intacta durante todo el experimento.
<!-- AC:END -->
