---
id: TASK-190
title: Runtime Bevy de producción compartido
status: In Progress
assignee: []
created_date: '2026-12-23T17:10:29Z'
updated_date: '2026-12-23T17:43:00Z'
labels:
  - agent-first
  - r2
dependencies: []
priority: high
ordinal: 190000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Compartir sistemas reales de gameplay entre preview, headless y exportación; reloj e inputs controlados.

Anclajes: crates/examples-bevy-harness/src/headless.rs; crates/editor-bevy/src/preview_runtime.rs.

Sucesora propuesta de TASK-173 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: crates/examples-bevy-harness/src/headless.rs; crates/editor-bevy/src/preview_runtime.rs.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B04 de bevy2d-agent-first-r2.zip (proposals/B04.md, intake.json). La clave B04 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Misma escena y entradas producen resultados equivalentes con tolerancias explícitas; fallo deliberado detectado en ambos perfiles; sin simulador paralelo.
- [ ] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->
