---
id: TASK-663
title: Planificar Logic Bricks sin copiar el grafo completo
status: To Do
assignee: []
created_date: '2026-12-28T09:38:10Z'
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
- [ ] #1 Mismo orden y salidas para un grafo ramificado sin clonar los vectores del activo al ordenar.
- [ ] #2 Un ciclo o nodo sin ejecutor aborta antes del primer efecto con el diagnóstico anterior.
<!-- AC:END -->
