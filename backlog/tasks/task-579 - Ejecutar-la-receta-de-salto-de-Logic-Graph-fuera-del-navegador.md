---
id: TASK-579
title: Ejecutar la receta de salto de Logic Graph fuera del navegador
status: Done
assignee: []
created_date: '2026-12-27T14:54:51Z'
updated_date: '2026-12-27T21:07:34Z'
labels: []
dependencies:
  - TASK-576
  - TASK-577
priority: high
ordinal: 579000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-05 · La demo de plataformas con LogicBinding puede quedar inmóvil fuera de la previsualización.
Intérprete y adaptadores de acciones del grafo.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-145, TASK-164, TASK-203, TASK-452, TASK-555
Prueba de receta real y de nodo no soportado. Actualizar deliberadamente solo la caracterización que cambia, con evidencia del antes y después.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-05), integración 2026-12-27 sobre a896843.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Compartir ejecución de sensor, condición y actuador usados por lga_recipe_jump. Traducir a la misma acción en el tick correspondiente sin nueva física.
- [ ] #2 Abrir demo-plataformas con Space y ArrowUp. Comparar pulso, dirección y reposo con Play. Tras reinicio no quedan listeners o estado anterior.
- [x] #3 Una operación del grafo sin ejecutor bloquea el build de la escena con puntero al nodo y sugerencia. Ampliar soporte solo por caso demostrado.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-27T21:07:34Z

---

Reconciliación TASK-608 (2026-12-27): casillas marcadas = rerun de cierre declarado + commit ancestro + artefacto en HEAD; re-verificación en la revisión actual NOT_RUN. AC2 sin marcar: cableado en ventana heredado; Space/ArrowUp reales NOT_RUN (ver TASK-575 AC2).

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
evaluate_logic_binding_headless en logic_evaluator.rs: mismo intérprete/bus/tick que Play, sensor por conjunto explícito del tick; Space y ArrowUp producen el mismo pulso impulse Vec2(0,1), reset limpia estado sin listeners. LogicError::UnsupportedNode como pre-flight bloqueante con puntero al nodo (vocabulario game.plan, sin submits parciales). Verificado por supervisor: task579_headless_logic 4/4; vecinas verdes (logic 67, gameplay-runtime 54). Commit e96f14d. Declarado: (a) play-window aún debe llamar a la API por tick — cableado recogido en TASK-578; (b) suite ignorada TASK-555 con --ignored da 1 fallo float (40.000004 vs 40.0) ajeno al diff, sin reescribir expectativa.
<!-- SECTION:FINAL_SUMMARY:END -->
