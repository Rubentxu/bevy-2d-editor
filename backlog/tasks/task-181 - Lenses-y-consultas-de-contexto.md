---
id: TASK-181
title: Lenses y consultas de contexto
status: In Progress
assignee: []
created_date: '2026-12-23T14:40:47Z'
updated_date: '2026-12-23T15:52:14Z'
labels:
  - agent-first
  - delivery:core
dependencies:
  - TASK-176
  - TASK-178
priority: medium
ordinal: 181000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Proyecciones gameplay, animation, level, visual, debug, testing y delivery; filtros y referencias navegables; no duplicar estado.
Anclajes: editor-application; editor-protocol.
Reconciliar antes de crear: TASK-44, TASK-53. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A11 de bevy2d-agent-first-backlog.zip (proposals/A11.md, intake.json). La clave A11 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Consulta focalizada sobre escena grande devuelve subconjunto correcto; medir tamaño frente a snapshot completo; capacidades coherentes.
- [ ] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->
