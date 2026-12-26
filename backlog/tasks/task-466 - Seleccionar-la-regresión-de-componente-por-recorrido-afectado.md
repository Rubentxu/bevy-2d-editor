---
id: TASK-466
title: Seleccionar la regresión de componente por recorrido afectado
status: In Progress
assignee: []
created_date: '2026-12-26T01:00:26Z'
updated_date: '2026-12-26T02:29:52Z'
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
- [ ] #1 Una prueba tabulada selecciona el escenario una vez para botón, controlador, manejador o gateway y ninguna para un cambio ajeno
- [ ] #2 Falta de prueba requerida produce escalado explícito. Quick mantiene alcance y no genera vídeo ni audio
- [ ] #3 Comparar perfiles sobre la misma revisión con mediana y p95, sin perder los controles de inventario y sin duplicar navegador
<!-- AC:END -->
