---
id: TASK-173
title: Runtime Bevy headless y reloj controlado
status: In Progress
assignee: []
created_date: '2026-12-23T14:39:34Z'
updated_date: '2026-12-23T14:59:40Z'
labels:
  - agent-first
  - delivery:core
dependencies:
  - TASK-172
priority: high
ordinal: 173000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Reutilizar sistemas de gameplay; separar presentación de simulación; entradas y ticks explícitos.
Anclajes: editor-bevy/src/preview_runtime.rs; logic_evaluator.rs; examples-bevy-harness.
Reconciliar antes de crear: TASK-147, TASK-149, TASK-159. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A03 de bevy2d-agent-first-backlog.zip (proposals/A03.md, intake.json). La clave A03 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Ejecutar escena real sin navegador ni ventana; repetir entradas y comparar estados con tolerancias documentadas; no duplicar física.
- [ ] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->
