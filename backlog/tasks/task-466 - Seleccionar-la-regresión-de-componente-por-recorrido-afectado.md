---
id: TASK-466
title: Seleccionar la regresión de componente por recorrido afectado
status: Done
assignee: []
created_date: '2026-12-26T01:00:26Z'
updated_date: '2026-12-26T02:34:54Z'
labels:
  - deuda-tecnica
  - consolidacion-r8
  - area:testing
  - clase:task
  - oleada:consolidacion-r8
dependencies: []
priority: medium
type: task
ordinal: 466000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R8-H · TASK-404, TASK-447, TASK-449. selection.mjs:634. Evitar huecos entre el botón y la mutación.
Origen: revision R8 (auditoria sobre 6ae2700, sondas en el paquete); hallazgos reproducidos por el auditor, no por ejecucion propia al integrar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Una prueba tabulada selecciona el escenario una vez para botón, controlador, manejador o gateway y ninguna para un cambio ajeno
- [x] #2 Falta de prueba requerida produce escalado explícito. Quick mantiene alcance y no genera vídeo ni audio
- [x] #3 Comparar perfiles sobre la misma revisión con mediana y p95, sin perder los controles de inventario y sin duplicar navegador
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tests TASK-466 3/3 en verde sobre e170b33. Auditoria con planes reales: solo el boton seleccionaba el curso; useSceneHandlers, scene-state-controller, EditorGateway y la ruta Rust no. Conjuntos exactos COURSE_ROUTE_FRONTEND/RUST con dedup y escalado a full sin fugas si falta testigo; coste selector ~1ms y +1 lane solo al tocar ruta exacta. Residuo de oleada (specs focales 459/460/463/465/467 huerfanas y rustIgnoredUnwired 14>13 por bench 463) -> sucesora TASK-468.
<!-- SECTION:FINAL_SUMMARY:END -->
