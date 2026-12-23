---
id: TASK-175
title: Testing SDK y recorrido de plataformas
status: In Progress
assignee: []
created_date: '2026-12-23T14:39:53Z'
updated_date: '2026-12-23T15:05:15Z'
labels:
  - agent-first
  - delivery:core
dependencies:
  - TASK-173
  - TASK-174
priority: high
ordinal: 175000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Reusar demo y escenarios UAT; assertions sobre estado real, input, ticks y exportación.
Anclajes: examples/demo-plataformas; frontend/tests/task41-canonical-game.spec.ts.
Reconciliar antes de crear: TASK-41, TASK-46, TASK-144..147. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A05 de bevy2d-agent-first-backlog.zip (proposals/A05.md, intake.json). La clave A05 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Agente crea y valida movimiento, salto y aterrizaje sin GUI; fallo deliberado de comportamiento detectado; comparar con recorrido GUI existente.
- [ ] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->
