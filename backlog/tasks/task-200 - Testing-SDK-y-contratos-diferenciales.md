---
id: TASK-200
title: Testing SDK y contratos diferenciales
status: Done
assignee: []
created_date: '2026-12-23T17:11:56Z'
updated_date: '2026-12-25T09:19:26Z'
labels:
  - agent-first
  - r2
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-190
  - TASK-192
  - TASK-193
  - TASK-194
priority: high
type: task
ordinal: 200000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Reutilizar escenarios TASK-46 y demo existente; mover reglas a dominio/headless sin eliminar cobertura exclusiva de GUI.

Anclajes: crates/examples-bevy-harness/tests; frontend/tests; pipelines.

Sucesora propuesta de TASK-175 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: crates/examples-bevy-harness/tests; frontend/tests; pipelines.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B14 de bevy2d-agent-first-r2.zip (proposals/B14.md, intake.json). La clave B14 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Mismo escenario verifica adaptadores aplicables; fallos deliberados detectados; inventario de tests sin huérfanos; medir ahorro sin repetir suites por costumbre.
- [ ] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->
