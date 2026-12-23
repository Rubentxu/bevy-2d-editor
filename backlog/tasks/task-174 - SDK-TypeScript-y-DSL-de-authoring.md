---
id: TASK-174
title: SDK TypeScript y DSL de authoring
status: In Progress
assignee: []
created_date: '2026-12-23T14:39:44Z'
updated_date: '2026-12-23T14:55:27Z'
labels:
  - agent-first
  - delivery:core
dependencies:
  - TASK-172
priority: high
ordinal: 174000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Derivar tipos TS del contrato; builders composables, comandos agrupados, errores discriminados; SDK Rust mediante API pública existente.
Anclajes: editor-protocol; frontend/src/services/scene-api.ts.
Reconciliar antes de crear: TASK-15..19, TASK-61. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A04 de bevy2d-agent-first-backlog.zip (proposals/A04.md, intake.json). La clave A04 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Programa TS crea escena con entidades y assets, guarda y reabre; prueba de compatibilidad y tipos; sin parser nuevo.
- [ ] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->
