---
id: TASK-194
title: SDK persistente y runtime programable
status: In Progress
assignee: []
created_date: '2026-12-23T17:11:04Z'
updated_date: '2026-12-23T19:06:44Z'
labels:
  - agent-first
  - r2
dependencies:
  - TASK-190
  - TASK-191
priority: high
ordinal: 194000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Transporte persistente compatible con SDK; exponer run, step, input, inspect, export y cancelación.

Anclajes: frontend/src/sdk/cli-transport.ts; crates/editor-application/src/bin/editor-mcp-server.rs.

Sucesora propuesta de TASK-174 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: frontend/src/sdk/cli-transport.ts; crates/editor-application/src/bin/editor-mcp-server.rs.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B08 de bevy2d-agent-first-r2.zip (proposals/B08.md, intake.json). La clave B08 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Mismo SDK con transporte corto y persistente; medir 100 operaciones equivalentes; runtime real y exportación compilada accesibles sin GUI.
- [ ] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->
