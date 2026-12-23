---
id: TASK-197
title: Observabilidad causal y evidencia incremental
status: In Progress
assignee: []
created_date: '2026-12-23T17:11:30Z'
updated_date: '2026-12-23T19:43:05Z'
labels:
  - agent-first
  - r2
dependencies:
  - TASK-190
  - TASK-194
priority: medium
ordinal: 197000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Exponer eventos, revisiones, consultas acotadas y recibos del runtime real; reutilizar lenses.

Anclajes: crates/examples-bevy-harness/src/headless.rs; frontend/src/components/RuntimeCausalityPanel.tsx.

Sucesora propuesta de TASK-178 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: crates/examples-bevy-harness/src/headless.rs; frontend/src/components/RuntimeCausalityPanel.tsx.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B11 de bevy2d-agent-first-r2.zip (proposals/B11.md, intake.json). La clave B11 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Diagnóstico de fallo identifica hechos observados; evidencia ligada a revisión, artefacto y entorno; consulta incremental medida frente a snapshot; no afirmar causalidad inferida como observada.
- [ ] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->
