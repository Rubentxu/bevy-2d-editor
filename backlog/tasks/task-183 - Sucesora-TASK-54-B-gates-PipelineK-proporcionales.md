---
id: TASK-183
title: 'Sucesora TASK-54-B: gates PipelineK proporcionales'
status: Done
assignee: []
created_date: '2026-12-23T14:41:07Z'
updated_date: '2026-12-25T09:19:29Z'
labels:
  - agent-first
  - delivery:core
  - area:tooling
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-175
priority: high
type: task
ordinal: 183000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Worker de contenedor único y environments reutilizados; eliminar npm duplicado; construir WASM una vez por clave; inventario de tests y selección conservadora; comentarios de una línea.
Anclajes: pipelines/ci/full.pipeline.kts; pipelines/gates/contracts.pipeline.kts; frontend/playwright*.config.ts.
Reconciliar antes de crear: TASK-54, TASK-121, TASK-110..113, TASK-125..127. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A13 de bevy2d-agent-first-backlog.zip (proposals/A13.md, intake.json). La clave A13 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Baseline frío/caliente y comparación; detectar tests huérfanos y fallo de regresión; conservar GUI crítica; no GitHub Actions.
- [x] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Gates PipelineK proporcionales con baseline medido en la misma maquina: las instalaciones npm y la construccion WASM se hacen una sola vez por clave (hash de lockfiles; fuentes Rust + Cargo.lock + frontend/package.json + toolchain) reutilizando el unico workspace local, eliminando la doble instalacion de docs-check y el segundo tsc+vite de la cohorte Playwright. Gate de contratos: caliente estable 29s en verde (antes 66.2s de fases incompleto y en rojo por nunca ejecutar tsc; frio B2 69s FAIL vs A3 102s PASS completando mas trabajo). Nueva etapa spec-inventory con tools/pipeline-inventory/orphans.mjs reejecutable: 177 specs en disco, 176 ejecutadas, 1 exclusion conocida (code-export.spec.ts por bug TASK-126) — reejecutada por el supervisor PASS exit 0; GUI critica intacta (84 pasos antes/despues); fallo deliberado invertido detectado en rojo y revertido a verde (worker). Sin GitHub Actions. Commits 1dedf21+bd9d8d9 en main local, sin push (incluye fix de formato prettier en sdk/client.ts que tenia el gate en rojo). LIMITES: pipeline completo y rendimiento e2e NOT_RUN (validados en compilacion y costes por componente: npm ci x3->x1, 18s de tsc+vite ahorrados); objetivo orientativo quick 60s cumplido en caliente (29s).
<!-- SECTION:FINAL_SUMMARY:END -->
