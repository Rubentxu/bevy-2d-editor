---
id: TASK-114
title: Escape desde el Inspector devuelve el foco al invocador (residuo TASK-97)
status: Done
assignee: []
created_date: '2026-12-14T22:21:09Z'
updated_date: '2026-12-25T09:19:15Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-99
priority: medium
type: task
ordinal: 114000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Residuo declarado de TASK-97 (anotado en su spec): Escape desde el Inspector sigue perdiendo el foco a BODY, forzando a usuario de teclado a renavegar desde el principio. Preexistente, fuera del alcance de aquella tarea.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Escape desde un campo del Inspector restaura el foco a un elemento invocador observable (nunca BODY)
- [x] #2 Gate nuevo o extension del de TASK-97 en verde en dos ejecuciones consecutivas
- [x] #3 Sin regresion en foco de TASK-42 ni en task97
<!-- AC:END -->

## Cierre (2026-12-15)

Escape en campos del Inspector revierte el borrador y restaura el foco al invocador (nunca BODY) en los tres casos: fila del hierarchy, pastilla Mixed y editor inline. Gate nuevo task114 3/3 x2; regresiones task97 y task42 verdes. Riesgo residual declarado por el worker: Escape sobre botones del Inspector sigue la via global de App (fuera del criterio de campos).

Evidencia: corrida PipelineK completa local SUCCESS sobre `5549200` (run `51c306b1-3d07-43c5-8fef-91c1a03291c7`, FULL_EXIT=0) tras dos intentos fallidos solo por contencion de otra sesion en esta maquina compartida (runs sellados ajenos; cada config afectada verde en aislamiento). Integracion por cherry-pick desde las ramas de worker; el codigo llego a origin/main con los pushes de backlog en la misma cadena y el gate verde lo valida sobre la revision exacta pusheada.
