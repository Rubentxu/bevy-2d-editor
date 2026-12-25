---
id: TASK-112
title: Promover a CI runtime-preview-v2 y CRUD de entidades por UI
status: Done
assignee: []
created_date: '2026-12-14T22:21:01Z'
updated_date: '2026-12-25T09:19:15Z'
labels:
  - ux
  - gui
  - tests
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-99
priority: medium
type: task
ordinal: 112000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 4 PARCIAL: runtime-preview-v2 (partida Play con gameplay), ui-entity-creation y entity-drag-drop (crear/borrar/drag de entidades por UI) existen fuera de CI; solo seleccionar por UI esta en CI (task42).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Los tres specs en verde en dos ejecuciones consecutivas por UI real (rescatados antes si caian)
- [x] #2 Corren en CI en pasos nombrados integrados en origin/main
- [x] #3 Play runtime y CRUD de entidades por UI quedan CUBIERTA en la matriz actualizada
<!-- AC:END -->

## Cierre (2026-12-15)

ui-entity-creation (endurecido con skip-welcome) y entity-drag-drop cableados y verdes; runtime-preview-v2 corre entero sin exclusiones tras TASK-123+TASK-124 (disparadores reales). Play runtime y CRUD por UI quedan cubiertos en la corrida consolidada.

Evidencia: corrida PipelineK completa local SUCCESS sobre `5549200` (run `51c306b1-3d07-43c5-8fef-91c1a03291c7`, FULL_EXIT=0) tras dos intentos fallidos solo por contencion de otra sesion en esta maquina compartida (runs sellados ajenos; cada config afectada verde en aislamiento). Integracion por cherry-pick desde las ramas de worker; el codigo llego a origin/main con los pushes de backlog en la misma cadena y el gate verde lo valida sobre la revision exacta pusheada.
