---
id: TASK-202
title: Aceptación independiente y benchmark integral
status: Done
assignee: []
created_date: '2026-12-23T17:12:14Z'
updated_date: '2026-12-25T09:19:26Z'
labels:
  - agent-first
  - r2
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-188
  - TASK-199
  - TASK-201
priority: high
type: task
ordinal: 202000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Revisión independiente del producto consumible, matriz de paridad y entrega desde checkout limpio; medir eficiencia frente al baseline.

Anclajes: backlog TASK-185; pipelines/ci/full.pipeline.kts.

Sucesora propuesta de TASK-185 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: backlog TASK-185; pipelines/ci/full.pipeline.kts.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B16 de bevy2d-agent-first-r2.zip (proposals/B16.md, intake.json). La clave B16 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Todas las operaciones públicas aplicables verificadas en CLI, SDK, MCP, WebMCP y Code Mode; juego exportado ejecutado y editable; aislamiento real y regresiones críticas PASS; tiempos, tokens si medibles, bytes y recursos registrados; NOT_RUN no equivale a PASS.
- [ ] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->
