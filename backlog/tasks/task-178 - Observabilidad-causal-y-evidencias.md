---
id: TASK-178
title: Observabilidad causal y evidencias
status: Done
assignee: []
created_date: '2026-12-23T14:40:20Z'
updated_date: '2026-12-25T09:19:25Z'
labels:
  - agent-first
  - delivery:core
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-173
priority: medium
type: task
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
- [x] #1 Diagnóstico de salto fallido identifica etapa observada; métricas coherentes con ejecución; evidencia obsoleta no se reutiliza.
- [x] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Registro causal por ejecucion en el HeadlessRunner (examples-bevy-harness/observability.rs): eventos derivados del diff before/after de SceneSnapshot por tick (entrada aplicada y efectos de sistemas reales: movimiento, salto, patrulla, colision/pickup) con seq, tick, run_id de correlacion, revision de escena SHA-256 estilo TASK-172 y entidad por nombre; consultas selectivas acotadas (entidad/tipo/rango de ticks, offset+limit clampado a 1000, total_matching); metricas derivadas del mismo log con flag de truncado a 100k eventos. Diagnostico de salto fallido por etapas probado (input=observed, impulse=MISSING, airborne=MISSING con first_missing_stage). Recibos de validacion atados a identidad (hash escena + secuencia de entradas + tolerancias): recibo de otra revision/entradas rechazado como stale, nunca PASS. Evidencia reejecutada por el supervisor con bld: causal_observability PASS 5/5, sin regresion en headless_runtime 4/4, platformer_scenario 2/2 ni lib 16/16 (worker). Commit b95e17b en main local, sin push. Limites: eventos por diff de snapshots (sin gravedad no hay evento grounded por transicion); coste de 2 snapshots extra por tick en harness; run_id reproducible entre procesos solo si se pasa explicito.
<!-- SECTION:FINAL_SUMMARY:END -->
