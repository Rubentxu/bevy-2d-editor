---
id: TASK-363
title: Deshacer pierde la seleccion de la entidad editada
status: Done
assignee: []
created_date: '2026-12-24T19:39:05Z'
updated_date: '2026-12-25T09:19:51Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 363000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido real: Ctrl+Z revierte el valor (translation x vuelve), pero la seleccion pasa a None y el inspector a No entity selected, obligando a reseleccionar en Hierarchy tras cada undo/redo. Hay que conservar la seleccion cuando la entidad sigue existiendo tras deshacer o rehacer, y limpiarla solo si la propia entidad desaparece por la operacion.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Tras Ctrl+Z y Ctrl+Y sobre una propiedad, la misma entidad sigue seleccionada con su inspector abierto
- [x] #2 Si undo elimina la entidad seleccionada, la limpieza de seleccion es intencionada y visible
<!-- AC:END -->
