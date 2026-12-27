---
id: TASK-579
title: Ejecutar la receta de salto de Logic Graph fuera del navegador
status: To Do
assignee: []
created_date: '2026-12-27T14:54:51Z'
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
- [ ] #1 Compartir ejecución de sensor, condición y actuador usados por lga_recipe_jump. Traducir a la misma acción en el tick correspondiente sin nueva física.
- [ ] #2 Abrir demo-plataformas con Space y ArrowUp. Comparar pulso, dirección y reposo con Play. Tras reinicio no quedan listeners o estado anterior.
- [ ] #3 Una operación del grafo sin ejecutor bloquea el build de la escena con puntero al nodo y sugerencia. Ampliar soporte solo por caso demostrado.
<!-- AC:END -->
