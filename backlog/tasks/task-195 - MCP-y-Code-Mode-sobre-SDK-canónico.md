---
id: TASK-195
title: MCP y Code Mode sobre SDK canónico
status: In Progress
assignee: []
created_date: '2026-12-23T17:11:12Z'
updated_date: '2026-12-23T19:22:55Z'
labels:
  - agent-first
  - r2
dependencies:
  - TASK-189
  - TASK-192
  - TASK-193
  - TASK-194
priority: high
ordinal: 195000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Derivar descubrimiento y esquemas del catálogo; eliminar listas divergentes; ejecutar el mismo SDK dentro de OpenSandbox.

Anclajes: editor-mcp-server.rs; editor-code-mode.rs; frontend/src/sdk.

Sucesora propuesta de TASK-176 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: editor-mcp-server.rs; editor-code-mode.rs; frontend/src/sdk.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B09 de bevy2d-agent-first-r2.zip (proposals/B09.md, intake.json). La clave B09 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Todas las capacidades aplicables invocables directamente o por composición; permisos explícitos; programa idéntico fuera/dentro del sandbox; medir llamadas, bytes y tokens reales si disponibles.
- [ ] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->
