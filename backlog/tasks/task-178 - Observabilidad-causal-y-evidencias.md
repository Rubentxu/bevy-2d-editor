---
id: TASK-178
title: Observabilidad causal y evidencias
status: In Progress
assignee: []
created_date: '2026-12-23T14:40:20Z'
updated_date: '2026-12-23T15:22:27Z'
labels:
  - agent-first
  - delivery:core
dependencies:
  - TASK-173
priority: medium
ordinal: 178000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Eventos con tick, revisión, entidad y correlación; consultas selectivas y métricas; recibos de validación con identidad de artefacto.
Anclajes: preview_runtime.rs; frontend/src/components/RuntimeCausalityPanel.tsx.
Reconciliar antes de crear: TASK-153, TASK-124. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A08 de bevy2d-agent-first-backlog.zip (proposals/A08.md, intake.json). La clave A08 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Diagnóstico de salto fallido identifica etapa observada; métricas coherentes con ejecución; evidencia obsoleta no se reutiliza.
- [ ] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->
