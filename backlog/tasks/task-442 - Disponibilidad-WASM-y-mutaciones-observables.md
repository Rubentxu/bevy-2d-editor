---
id: TASK-442
title: Disponibilidad WASM y mutaciones observables
status: Done
assignee: []
created_date: '2026-12-25T22:02:17Z'
updated_date: '2026-12-25T22:27:14Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:gateway
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: high
type: task
ordinal: 442000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
E-014: caracterizar por separado export ausente y mutación fallida; reutilizar inventario y errores existentes.
Reserva: gateway
Referencias: EditorGateway.ts, engine-bridge.ts, useLogicGraph.ts, flujo Add Component
Antecedentes: TASK-5, TASK-336, TASK-427, TASK-429
Origen: feedback del curso (R7 ampliado, evidencia E-*/L9 del paquete); sin milestone nuevo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Export ausente identificado como capacidad no disponible; polling no repite errores indefinidamente y recupera cuando procede.
- [x] #2 Add Component exitoso verifica tarjeta, campo y documento; fallo muestra causa y no comunica éxito.
- [x] #3 Pruebas Node de degradación y recuperación y Playwright focal con WASM real; conservar acciones no afectadas.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 64da13e (worker: SCENE-OBSERVATION 133 aserciones y Playwright WASM real 2 passed en puerto propio). Codigo estable export_not_available distingue capacidad ausente de mutacion fallida (dispatch parsea sobre tipado); polling entrega el mismo error una vez y recupera; Add Component verifica tarjeta+campo+documento y el fallo muestra causa sin comunicar exito. Residuales declarados: sitios inline world/gallery sin codigo nuevo, rechazo kernel real sin inyeccion no reproducido.
<!-- SECTION:FINAL_SUMMARY:END -->
