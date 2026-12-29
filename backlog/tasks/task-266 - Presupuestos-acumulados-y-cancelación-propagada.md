---
id: TASK-266
title: Presupuestos acumulados y cancelación propagada
status: Done
assignee: []
created_date: '2026-12-24T13:55:06Z'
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
  - TASK-265
priority: medium
type: task
ordinal: 266000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Presupuesto acumulado por sesión de experimentación (variantes retenidas, bytes, tiempo) además del límite por ejecución, con expiración de candidatos descartados, límite de concurrencia y cancelación propagada a la generación activa (no solo entre pasos). Anclas: crates/editor-application/src/experiments.rs, crates/editor-application/src/extension/generator/sandbox.rs. Sucesora: TASK-250, TASK-261 (Done, no reabrir). Reutilizar core, Bevy y servicios existentes; sin motores, registros ni SDK paralelos; PipelineK local, sin GitHub Actions. Livingstone aplazado. [Creada desde la auditoría técnica Creative Composition (2026-12-24, commit 5dfe6ee); reconciliada vía CLI oficial contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Al superar el presupuesto de sesión, nuevas variantes se rechazan tipadas sin ejecutar; los candidatos descartados expiran y liberan memoria.
- [x] #2 Cancelar durante una generación activa detiene el trabajo medible (tiempo/bytes) y no deja candidatos a medias publicables.
<!-- AC:END -->
