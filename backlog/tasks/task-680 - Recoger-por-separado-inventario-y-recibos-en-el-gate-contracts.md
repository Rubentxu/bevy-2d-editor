---
id: TASK-680
title: Recoger por separado inventario y recibos en el gate contracts
status: To Do
assignee: []
created_date: '2026-12-28T12:41:10Z'
labels:
  - pipelines
  - r25
  - r25-10
dependencies: []
priority: medium
ordinal: 680000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-10 · pipelines/gates/contracts.pipeline.kts:56 encadena inventario y recibos con &&; un fallo silencia la segunda señal. Ejecutar ambas suites con recogida separada.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Inventario y recibos se ejecutan con recogida separada de resultados y salida global fallida si falla cualquiera de las dos suites.
- [ ] #2 Forzar fallo en cada lado y en ambos; ninguna suite se ejecuta dos veces si ya emitió evidencia de la misma revisión.
<!-- AC:END -->
