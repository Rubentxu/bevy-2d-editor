---
id: TASK-663
title: Planificar Logic Bricks sin copiar el grafo completo
status: Done
assignee: []
created_date: '2026-12-28T09:38:10Z'
updated_date: '2026-12-28T10:26:35Z'
labels:
  - logic-bricks
  - r24
  - r24-10a
dependencies: []
priority: medium
ordinal: 663000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-10a · El adaptador construye un activo temporal clonando nodos y aristas aunque ya dispone del grafo.
Separar validación y ordenación usando LogicGraphDialect sobre el activo prestado y el algoritmo de graph_kernel. Evitar una segunda caché.
Antecedentes TASK-579
Base 1245cc5 · crates/editor-bevy/src/logic_evaluator.rs:603
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Mismo orden y salidas para un grafo ramificado sin clonar los vectores del activo al ordenar.
- [x] #2 Un ciclo o nodo sin ejecutor aborta antes del primer efecto con el diagnóstico anterior.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
topological_sort recibe &LogicGraphAsset y usa LogicGraphDialect prestado con el Kahn de graph_kernel; sin activo temporal ni segunda caché; validate_executors/plan_execution_order antes de evaluar. Evidencia: CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-bevy --lib logic_evaluator -> 65 passed (supervisor reverificado). Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
