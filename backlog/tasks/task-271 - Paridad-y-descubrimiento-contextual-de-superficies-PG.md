---
id: TASK-271
title: Paridad y descubrimiento contextual de superficies PG
status: Done
assignee: []
created_date: '2026-12-24T13:55:45Z'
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
  - TASK-269
priority: medium
type: task
ordinal: 271000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Cerrar la paridad declarada de las superficies creadas por el evolutivo (selección, ChangeSets, descubrimiento, experimentos, playtest, galería, playground) en inventario y matriz, y que el descubrimiento contextual devuelva solo capacidades verificadas por superficie. Anclas: crates/editor-protocol/src/inventory.rs, crates/editor-application/src/discovery.rs. Sucesora: TASK-238, TASK-249 (Done, no reabrir). Reutilizar core, Bevy y servicios existentes; sin motores, registros ni SDK paralelos; PipelineK local, sin GitHub Actions. Livingstone aplazado. [Creada desde la auditoría técnica Creative Composition (2026-12-24, commit 5dfe6ee); reconciliada vía CLI oficial contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Matriz de paridad generada sin huecos sin declarar para las entradas PG; cada celda con evidencia o limitación nombrada.
- [x] #2 Una consulta de descubrimiento no ofrece capacidades de superficies donde no están implementadas.
<!-- AC:END -->
