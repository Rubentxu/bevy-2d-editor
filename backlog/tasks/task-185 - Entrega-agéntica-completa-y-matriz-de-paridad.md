---
id: TASK-185
title: Entrega agéntica completa y matriz de paridad
status: In Progress
assignee: []
created_date: '2026-12-23T14:41:25Z'
updated_date: '2026-12-23T16:18:47Z'
labels:
  - agent-first
  - delivery:core
dependencies:
  - TASK-177
  - TASK-178
  - TASK-179
  - TASK-180
  - TASK-182
  - TASK-183
  - TASK-184
priority: high
ordinal: 185000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Agente externo crea, modifica, simula, diagnostica, renderiza y exporta juego; documentar instalación y ejemplos ejecutables.
Anclajes: examples/demo-plataformas; CLI; SDK; MCP; WebMCP.
Reconciliar antes de crear: TASK-99, TASK-144..146, TASK-61, TASK-64. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A15 de bevy2d-agent-first-backlog.zip (proposals/A15.md, intake.json). La clave A15 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Ejecutar desde checkout limpio con artefactos reales; matriz de capacidades públicas sin huecos no declarados; GUI smoke y exportación compilada; revisión independiente.
- [ ] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->
