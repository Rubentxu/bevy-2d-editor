---
id: TASK-366
title: 'Jerga tecnica en primera pantalla: ids crudos y terminos internos visibles'
status: In Progress
assignee: []
created_date: '2026-12-24T19:39:31Z'
updated_date: '2026-12-24T20:18:53Z'
labels:
  - ux
dependencies: []
priority: low
ordinal: 366000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido real: toda la UI esta en ingles con terminos internos en primera pantalla (Sprite2D asset field, resources/, Last rebuild:user_edit, id ent_179 en Hierarchy). Para un usuario nuevo en español es friccion. Sin traducir toda la UI en esta tarea: hay que sustituir identificadores crudos por etiquetas legibles en Hierarchy y primera pantalla (nombre de entidad o Entity N visible con el id solo en detalle), y mover la jerga de diagnostico a secciones plegables, conservando los terminos tecnicos exactos en el detalle.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Hierarchy muestra etiquetas legibles para las entidades, nunca el id crudo como texto principal
- [ ] #2 La primera pantalla no expone rutas, claves ni valores de diagnostico como texto principal
<!-- AC:END -->
