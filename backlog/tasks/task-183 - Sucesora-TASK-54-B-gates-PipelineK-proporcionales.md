---
id: TASK-183
title: 'Sucesora TASK-54-B: gates PipelineK proporcionales'
status: In Progress
assignee: []
created_date: '2026-12-23T14:41:07Z'
updated_date: '2026-12-23T16:00:54Z'
labels:
  - agent-first
  - delivery:core
dependencies:
  - TASK-175
priority: high
ordinal: 183000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Worker de contenedor único y environments reutilizados; eliminar npm duplicado; construir WASM una vez por clave; inventario de tests y selección conservadora; comentarios de una línea.
Anclajes: pipelines/ci/full.pipeline.kts; pipelines/gates/contracts.pipeline.kts; frontend/playwright*.config.ts.
Reconciliar antes de crear: TASK-54, TASK-121, TASK-110..113, TASK-125..127. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A13 de bevy2d-agent-first-backlog.zip (proposals/A13.md, intake.json). La clave A13 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Baseline frío/caliente y comparación; detectar tests huérfanos y fallo de regresión; conservar GUI crítica; no GitHub Actions.
- [ ] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->
