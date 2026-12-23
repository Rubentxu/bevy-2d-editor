---
id: TASK-198
title: Render offscreen y exportación de producción
status: In Progress
assignee: []
created_date: '2026-12-23T17:11:38Z'
updated_date: '2026-12-23T20:03:44Z'
labels:
  - agent-first
  - r2
dependencies:
  - TASK-190
  - TASK-194
priority: high
ordinal: 198000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Renderizar escena real y animación sin ventana; validar equivalencia visual y exportación ejecutable.

Anclajes: crates/examples-bevy-harness; crates/editor-bevy.

Sucesora propuesta de TASK-179 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: crates/examples-bevy-harness; crates/editor-bevy.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B12 de bevy2d-agent-first-r2.zip (proposals/B12.md, intake.json). La clave B12 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 PNG y fotogramas reales con assets; comparación con GUI bajo tolerancias; exportación compilada y ejecutada; GPU ausente queda NOT_RUN.
- [ ] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->
