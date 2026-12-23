---
id: TASK-177
title: Code Mode aislado y composición
status: In Progress
assignee: []
created_date: '2026-12-23T14:40:11Z'
updated_date: '2026-12-23T15:11:55Z'
labels:
  - agent-first
  - delivery:core
dependencies:
  - TASK-176
  - TASK-175
priority: high
ordinal: 177000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Evaluar OpenSandbox como proveedor; SDK TS con permisos mínimos, presupuesto y cancelación; sin secretos del host ni red por defecto.
Anclajes: editor-application; editor-protocol.
Reconciliar antes de crear: TASK-55. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A07 de bevy2d-agent-first-backlog.zip (proposals/A07.md, intake.json). La clave A07 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Programa compuesto crea y valida escena real; límites y denegaciones comprobados; medir llamadas, tokens y duración frente a MCP directo.
- [ ] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->
