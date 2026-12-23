---
id: TASK-193
title: 'SDK y DSL: lógica y animación'
status: In Progress
assignee: []
created_date: '2026-12-23T17:10:55Z'
updated_date: '2026-12-23T18:53:04Z'
labels:
  - agent-first
  - r2
dependencies:
  - TASK-191
priority: high
ordinal: 193000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Exponer grafos, sensores, actuadores, clips, marcadores y transiciones mediante SDK y CLI; DSL como composición de primitivas.

Anclajes: frontend/src/sdk; crates/editor-protocol/src/capabilities.rs.

Sucesora propuesta de TASK-174 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: frontend/src/sdk; crates/editor-protocol/src/capabilities.rs.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B07 de bevy2d-agent-first-r2.zip (proposals/B07.md, intake.json). La clave B07 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Crear y modificar grafo y animación reales; validar undo, errores y persistencia; ningún parser ni motor paralelo.
- [ ] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->
