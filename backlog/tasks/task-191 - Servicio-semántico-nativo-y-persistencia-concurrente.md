---
id: TASK-191
title: Servicio semántico nativo y persistencia concurrente
status: In Progress
assignee: []
created_date: '2026-12-23T17:10:38Z'
updated_date: '2026-12-23T18:27:31Z'
labels:
  - agent-first
  - r2
dependencies:
  - TASK-187
priority: high
ordinal: 191000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Centralizar comandos, revisiones y errores; validar atomicidad y recuperación entre escritores.

Anclajes: crates/editor-application/src/bin/editor-scene-cli.rs; src/adapters/filesystem.rs; src/session.rs.

Sucesora propuesta de TASK-172 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: crates/editor-application/src/bin/editor-scene-cli.rs; src/adapters/filesystem.rs; src/session.rs.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B05 de bevy2d-agent-first-r2.zip (proposals/B05.md, intake.json). La clave B05 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 CLI y MCP consumen servicio común; dos escritores con misma revisión no pierden cambios; recuperación y undo verificados; formatos web compatibles.
- [ ] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->
