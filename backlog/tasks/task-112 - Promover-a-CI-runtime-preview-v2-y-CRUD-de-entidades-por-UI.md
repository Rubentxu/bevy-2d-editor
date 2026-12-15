---
id: TASK-112
title: Promover a CI runtime-preview-v2 y CRUD de entidades por UI
status: In Progress
assignee: []
created_date: '2026-12-14T22:21:01Z'
labels:
  - ux
  - gui
  - tests
dependencies:
  - TASK-99
priority: medium
ordinal: 112000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 4 PARCIAL: runtime-preview-v2 (partida Play con gameplay), ui-entity-creation y entity-drag-drop (crear/borrar/drag de entidades por UI) existen fuera de CI; solo seleccionar por UI esta en CI (task42).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Los tres specs en verde en dos ejecuciones consecutivas por UI real (rescatados antes si caian)
- [ ] #2 Corren en CI en pasos nombrados integrados en origin/main
- [ ] #3 Play runtime y CRUD de entidades por UI quedan CUBIERTA en la matriz actualizada
<!-- AC:END -->


## Estado (2026-12-15)

Parcial: ui-entity-creation (endurecido) y entity-drag-drop cableados y verdes 2x en el worker. runtime-preview-v2 cableado 7/9 con grep-invert explicito sobre sus dos tests de contrato condicional (rojos deterministicos): el cierre completo de esta tarea espera a TASK-123.
