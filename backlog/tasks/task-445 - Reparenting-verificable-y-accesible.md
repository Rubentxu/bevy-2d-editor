---
id: TASK-445
title: Reparenting verificable y accesible
status: Done
assignee: []
created_date: '2026-12-25T22:02:43Z'
updated_date: '2026-12-25T22:32:45Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:hierarchy
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: medium
type: task
ordinal: 445000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
E-013: tres intentos fallidos no prueban defecto del producto; caracterizar gesto real y reutilizar SceneApi.
Reserva: hierarchy
Referencias: Hierarchy, scene-api.ts, grab handle (localizar)
Antecedentes: TASK-16, TASK-30, ADR-0025
Origen: feedback del curso (R7 ampliado, evidencia E-*/L9 del paquete); sin milestone nuevo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Sonda sin vídeo verifica gesto soportado y resultado semántico padre/hijo.
- [x] #2 Ruta accesible por teclado o menú existente permite reparent sin arrastre; errores visibles y ciclos rechazados.
- [x] #3 Prueba focal de reparent y Undo; documentar gesto real sin inventar HTML5 DnD.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 6035ba4 (worker: sonda 5 passed sin video en puerto propio y regresion TASK-30/16/entity-drag-drop 24 passed). Gesto real caracterizado: HTML5 sobre la fila completa con estado React (sin grab handle ni payload DataTransfer; los 3 fallos del curso no prueban defecto). Ruta accesible: flujo Space grab/drop de TASK-30 ahora descubrible con hint + Move to scene root en menu contextual via SceneApi existente; ciclos rechazados con toast visible y arbol intacto; Undo verificado. Ratón real y camino virtualizado no ejercitados: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
