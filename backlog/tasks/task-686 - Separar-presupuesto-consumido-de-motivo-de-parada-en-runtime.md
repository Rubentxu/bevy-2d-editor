---
id: TASK-686
title: Separar presupuesto consumido de motivo de parada en runtime
status: Done
assignee: []
created_date: '2026-12-28T12:42:15Z'
updated_date: '2026-12-28T13:58:06Z'
labels:
  - r25
  - r25-16
  - runtime
dependencies: []
priority: low
ordinal: 686000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-16 · runtime_service.rs:258,2082 distingue implícitamente entre exceder presupuesto y parar antes de otra operación; al superar el objetivo en la última orden budget_exceeded queda false. Separar presupuesto consumido y motivo de parada.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Presupuesto consumido y motivo de parada quedan separados conservando el límite blando por operación documentado.
- [x] #2 Probados 9999, 10000 y 10001 ticks con y sin operación posterior (budget_exceeded no queda en false al superar el objetivo en la última orden).
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
budget_exceeded se deriva solo del consumo (ticks_spent > MAX_BATCH_TICKS) con campos aditivos budget_consumed/budget_limit/stop_reason/stopped_due_to_budget; el límite blando por operación se conserva (la orden que cruza ejecuta entera). Evidencia: runtime_inspect627 -> 30 passed reverificado (9999/10000/10001 con y sin operación posterior) y runtime_batch628 3 passed del worker. Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
