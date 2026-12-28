---
id: TASK-671
title: >-
  Corregir la expectativa de sondeo de plantilla en el test de inventario
  (TASK-607)
status: To Do
assignee: []
created_date: '2026-12-28T12:39:40Z'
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
- [ ] #1 La expectativa obsoleta se sustituye por el sondeo único en Rust (probe_template en game_build.rs) conservando precedencia y timings del wrapper.
- [ ] #2 Con la plantilla contadora de TASK-649 y argumentos rechazados: un sondeo válido y cero sondeos con argumentos rechazados, atravesando también scripts/build-game.sh; el test TASK-607 y la etapa contracts pasan.
<!-- AC:END -->
