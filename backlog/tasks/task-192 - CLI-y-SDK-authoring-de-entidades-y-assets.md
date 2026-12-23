---
id: TASK-192
title: 'CLI y SDK: authoring de entidades y assets'
status: In Progress
assignee: []
created_date: '2026-12-23T17:10:46Z'
updated_date: '2026-12-23T18:39:47Z'
labels:
  - agent-first
  - r2
dependencies:
  - TASK-191
priority: high
ordinal: 192000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Exponer operaciones semánticas de proyecto, escena, entidades, componentes, assets, materiales y tilemaps sin reconstruir JSON.

Anclajes: editor-scene-cli.rs; frontend/src/sdk/client.ts.

Sucesora propuesta de TASK-172 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: editor-scene-cli.rs; frontend/src/sdk/client.ts.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B06 de bevy2d-agent-first-r2.zip (proposals/B06.md, intake.json). La clave B06 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Paridad por operación con GUI, resultados y errores equivalentes; importación y edición reales; pruebas de contrato sin navegador.
- [ ] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->
