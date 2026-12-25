---
id: TASK-396
title: DSL PipelineK legible con herramientas reutilizables
status: Done
assignee: []
created_date: '2026-12-25T11:00:51Z'
updated_date: '2026-12-25T12:14:35Z'
labels:
  - deuda-tecnica
  - consolidacion-r4
  - area:ci
  - clase:task
  - oleada:consolidacion-tecnica
dependencies: []
priority: medium
type: task
ordinal: 396000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Extraer lógica shell repetida a herramientas existentes o mínimas; comentarios breves de una línea solo cuando imprescindibles.
Ámbito: pipelines/ci/quick.pipeline.kts; tools/
Referencias: TASK-243, TASK-348, TASK-386
Verificación: validación PipelineK y Quick
Sucesora residual de TASK-243, TASK-348, TASK-386 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Pipeline expresa etapas sin duplicar lógica operativa; errores y limpieza temporal preservados.
- [x] #2 Validación compile-only y pruebas negativas de herramientas; Quick completo sin regresión.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: Quick SUCCESS y tree-key.sh == treeKey del receipt (c4c557fc...) sobre 26b104c. Extraido a tools/: tree-key.sh (4 sitios), check-quick-receipt.mjs (2), alsa-prelude.sh (3), npm-ci-if-stale.sh (12); equivalencia vieja==nueva probada y negativos en rojo con causa. Corridas completas de contracts/full/release/maintenance NO ejecutadas (compile-only x5 + stage literal): declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
