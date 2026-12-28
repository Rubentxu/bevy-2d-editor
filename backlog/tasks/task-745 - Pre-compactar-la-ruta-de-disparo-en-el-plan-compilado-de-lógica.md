---
id: TASK-745
title: Pre-compactar la ruta de disparo en el plan compilado de lógica
status: Done
assignee: []
created_date: '2026-12-28T23:18:51Z'
updated_date: '2026-12-28T23:19:12Z'
labels:
  - r26
  - perf
dependencies: []
priority: medium
ordinal: 745000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora de la optimización de TASK-734: el plan compilado por asset resuelve una vez por nodo el evaluador, el overlay de sensor y la plantilla de actuador (impulso, eje/velocidad, delta de salud, SignalId validado, clip, destino translate), y comparte el asset como snapshot Rc en vez de clonarlo por actor/tick. Por tick quedan solo la puerta de disparo sin clonar (matriz Trigger de TASK-724) y el envío tipado. Solo cambia la representación; la caracterización del wire ActuatorIntent/Trigger corre en verde antes y después.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Benchmark reproducible antes/después (100 actores x 200 ticks, counting allocator) con reducción medible en tiempo y asignaciones por tick.
- [x] #2 Equivalencia semántica: mismos ActuatorIntent/Trigger que TASK-724 (checksums idénticos, caracterización en verde en HEAD y tras el cambio).
- [x] #3 Suites focales de logic_evaluator y lib editor-bevy en verde.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; integrada como 8047e8d (candidato e6ccd8d de worktree aislado vía índice temporal). Benchmark 100 actores x 200 ticks debug: fan-out de disparo mean 6725->1862 us (-72%), allocs/tick 13400->4300 (-68%), bytes/tick -84%; receta jump -73%/-75%/-86%; checksums idénticos. Tests: task738_trigger_path 6 passed (verde antes y después), logic_evaluator 73, lib editor-bevy 606 passed/1 ignored, task734 3, actuator_parity 5. NOT_RUN: gates PipelineK, suite workspace, Play en navegador. Nota: este trabajo se delegó inicialmente como TASK-738 por un brief erróneo del supervisor; la ficha real de 738 es Preview/clips y se re-delega aparte.
<!-- SECTION:FINAL_SUMMARY:END -->
