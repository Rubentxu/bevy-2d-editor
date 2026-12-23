---
id: TASK-179
title: Render offscreen y comprobación visual
status: In Progress
assignee: []
created_date: '2026-12-23T14:40:29Z'
updated_date: '2026-12-23T15:27:45Z'
labels:
  - agent-first
  - delivery:core
dependencies:
  - TASK-173
priority: medium
ordinal: 179000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Renderizar mediante Bevy real sin ventana; captura por cámara, región y tick; tolerancias visuales explícitas.
Anclajes: editor-bevy; examples-bevy-harness.
Reconciliar antes de crear: TASK-57..60. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A09 de bevy2d-agent-first-backlog.zip (proposals/A09.md, intake.json). La clave A09 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 PNG real de escena con sprites y animación; comparación con referencia interactiva; ausencia de GPU declarada NOT_RUN.
- [ ] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->
