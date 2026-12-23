---
id: TASK-176
title: MCP y descubrimiento progresivo
status: In Progress
assignee: []
created_date: '2026-12-23T14:40:02Z'
updated_date: '2026-12-23T15:08:01Z'
labels:
  - agent-first
  - delivery:core
dependencies:
  - TASK-174
priority: high
ordinal: 176000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Evaluar rmcp; exponer discover, describe, inspect y operaciones acotadas; stdio local inicialmente; consultas paginadas y filtros.
Anclajes: editor-protocol; catálogo de capacidades.
Reconciliar antes de crear: TASK-45. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A06 de bevy2d-agent-first-backlog.zip (proposals/A06.md, intake.json). La clave A06 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cliente MCP real descubre tipos y modifica proyecto autorizado; respuestas acotadas; paridad con CLI y errores estructurados.
- [ ] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->
