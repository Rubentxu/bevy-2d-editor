---
id: TASK-403
title: Runner Node compartido y PipelineK autoexplicativo
status: Done
assignee: []
created_date: '2026-12-25T14:52:09Z'
updated_date: '2026-12-25T16:07:12Z'
labels:
  - deuda-tecnica
  - consolidacion-r5
  - area:ci
  - clase:task
  - oleada:deuda-r5
dependencies: []
priority: medium
type: task
ordinal: 403000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Eliminar duplicación de esbuild, descubrimiento y limpieza; perfiles explícitos, sin nuevo framework.
Reserva: CI
Referencias: tools/pipeline-inventory/selection.mjs, pipelines/ci/quick.pipeline.kts
Antecedentes: TASK-396, TASK-399
Verificación: Pruebas Node y Quick
Sucesora residual de TASK-396, TASK-399 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Quick y selector invocan la misma herramienta; inventario equivalente.
- [x] #2 Limpieza temporal en éxito y fallo; errores conservan salida y código.
- [x] #3 DSL sin comentarios históricos extensos; Quick caliente dentro de objetivo.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: inventory.test 42/42, budget PASS y Quick SUCCESS sobre faf2ff5. Runner unico node-proofs.mjs (perfiles quick/all) invocado por Quick y selector; limpieza en finally con codigos de hijo preservados (negativos exit7/exit5 sin restos); inventario equivalente; DSL recortado a una linea por stage. Contracts/full completos NOT_RUN declarados.
<!-- SECTION:FINAL_SUMMARY:END -->
