---
id: TASK-680
title: Recoger por separado inventario y recibos en el gate contracts
status: Done
assignee: []
created_date: '2026-12-28T12:41:10Z'
updated_date: '2026-12-28T13:13:03Z'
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
- [x] #1 Inventario y recibos se ejecutan con recogida separada de resultados y salida global fallida si falla cualquiera de las dos suites.
- [x] #2 Forzar fallo en cada lado y en ambos; ninguna suite se ejecuta dos veces si ya emitió evidencia de la misma revisión.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
La etapa suite-inventory-tool-tests recoge ambos códigos por separado (inv/rec) e imprime ambas salidas fallando al final si cualquiera falla; una ejecución por suite y sin vía de reutilización por recibo para ninguna. Evidencia: gate real recogió ambas suites pese al fallo de la primera y el harness de fallos inducidos (3,0)/(0,5)/(3,5) dio exit global 1 con ambas EXEC. NOT_RUN: verde completo del gate contracts hasta fijar en el perfil quick los proofs de TASK-675 (huérfanos node detectados; seguimiento como parte de la oleada). Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
