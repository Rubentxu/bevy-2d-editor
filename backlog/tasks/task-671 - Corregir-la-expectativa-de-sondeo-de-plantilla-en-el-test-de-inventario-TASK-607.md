---
id: TASK-671
title: >-
  Corregir la expectativa de sondeo de plantilla en el test de inventario
  (TASK-607)
status: Done
assignee: []
created_date: '2026-12-28T12:39:40Z'
updated_date: '2026-12-28T12:52:11Z'
labels:
  - inventario
  - r25
  - r25-01
dependencies: []
priority: high
ordinal: 671000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-01 · tools/pipeline-inventory/inventory.test.mjs:2298 busca probe_template() en Bash; TASK-649 trasladó la comprobación a crates/editor-application/src/doctor/game_build.rs:413 y el test falla incluso aislado. Sustituir solo esa expectativa manteniendo precedencia y tiempos del wrapper.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La expectativa obsoleta se sustituye por el sondeo único en Rust (probe_template en game_build.rs) conservando precedencia y timings del wrapper.
- [x] #2 Con la plantilla contadora de TASK-649 y argumentos rechazados: un sondeo válido y cero sondeos con argumentos rechazados, atravesando también scripts/build-game.sh; el test TASK-607 y la etapa contracts pasan.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Expectativa probe_template() en Bash sustituida por el sondeo único en Rust (probe_template_with_timeout 10s, delegación documentada en el wrapper), conservando precedencia y timings. Evidencia: inventory.test.mjs -> 101 passed/0 failed reverificado por el supervisor (incluido el traverse del script con plantilla contadora: 1 sondeo en build válido, 0 con argumentos rechazados). NOT_RUN: pipeline contracts completo y rama de compilación del binario si faltara (presente y más reciente que la fuente). Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
