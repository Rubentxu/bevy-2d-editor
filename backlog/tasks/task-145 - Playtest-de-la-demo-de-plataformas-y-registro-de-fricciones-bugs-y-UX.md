---
id: TASK-145
title: Playtest de la demo de plataformas y registro de fricciones, bugs y UX
status: To Do
assignee: []
created_date: '2026-12-16T14:54:14Z'
updated_date: '2026-12-16T14:54:25Z'
labels:
  - demo
  - ux
  - qa
dependencies:
  - TASK-144
priority: high
ordinal: 145000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Depende de la demo de TASK-144. Jugar la demo de verdad (Play en el editor y, si el flujo lo permite, exportacion/harness): recorrer el nivel completo, intentar saltos dificiles, caidas, limites del mapa; registrar por friccion/bug/carencia: pasos exactos, evidencia (captura/video frames), severidad y si bloquea terminar el nivel. Evaluar tambien el flujo de vuelta al editor (parar Play, editar tras jugar, guardar/recargar la demo). Salida: registro de playtest en /tmp/demo-plataformas/ con tabla de hallazgos; sin tocar producto.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Recorrido completo intentado con registro de cada friccion/bug con evidencia y severidad
- [ ] #2 Flujo jugar->parar->editar->guardar->recargar verificado con evidencia
- [ ] #3 Cero ediciones de producto
<!-- AC:END -->
