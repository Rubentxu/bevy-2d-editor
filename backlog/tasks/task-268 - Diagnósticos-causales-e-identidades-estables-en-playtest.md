---
id: TASK-268
title: Diagnósticos causales e identidades estables en playtest
status: Done
assignee: []
created_date: '2026-12-24T13:55:21Z'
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
  - TASK-267
priority: medium
type: task
ordinal: 268000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Separar observación (primera divergencia), hipótesis ordenadas por evidencia y corrección verificada: la divergencia de posición ya no se interpreta directamente como corrección de authoring, y las entidades se identifican por StableId, no por nombre. Anclas: crates/editor-application/src/playtest.rs (correction_for), crates/gameplay-runtime/src/replay.rs. Sucesora: TASK-254 (Done, no reabrir). Reutilizar core, Bevy y servicios existentes; sin motores, registros ni SDK paralelos; PipelineK local, sin GitHub Actions. Livingstone aplazado. [Creada desde la auditoría técnica Creative Composition (2026-12-24, commit 5dfe6ee); reconciliada vía CLI oficial contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Ante una divergencia sembrada, el diagnóstico nombra la observación y las hipótesis compatibles sin afirmar una causa no probada.
- [x] #2 Con nombres de entidad duplicados, la propuesta de corrección apunta al StableId correcto o se niega tipada.
<!-- AC:END -->
