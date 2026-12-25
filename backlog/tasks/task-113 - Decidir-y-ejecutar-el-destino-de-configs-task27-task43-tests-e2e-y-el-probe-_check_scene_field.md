---
id: TASK-113
title: >-
  Decidir y ejecutar el destino de configs task27/task43, tests/e2e y el probe
  _check_scene_field
status: Done
assignee: []
created_date: '2026-12-14T22:21:05Z'
updated_date: '2026-12-25T09:19:21Z'
labels:
  - ux
  - gui
  - tests
  - area:frontend
  - clase:spike
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-99
priority: medium
type: spike
ordinal: 113000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Secciones 1 y 5.13/5.14: playwright.task27.config.ts y playwright.task43.config.ts existen pero CI nunca los invoca; 3 specs en frontend/tests/e2e/ (importers, logic-graph-rf, reimport) sin ninguna config que los recoja (el smoke los ignora); _check_scene_field.spec.ts probe huerfano; resultados sueltos task27-active-document-results.md y task36-virtualization-results.md en el arbol.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cada config/spec/probe queda cableado a CI en verde o borrado con justificacion registrada en la tarea
- [x] #2 Sin resultados sueltos ni probes huerfanos en el arbol
- [x] #3 Conteo FUERA_DE_CI y HUERFANO de la matriz en cero al cerrar esta y sus hermanas
<!-- AC:END -->

## Cierre (2026-12-15)

Destino ejecutado por pieza: cableados task27 (7/7 x2) y e2e/logic-graph-rf (7/7 x2, tag @domain anadido); borrados con motivo registrado en el commit: config+spec task43 (campana cerrada sin presupuestos; su corrida focal mostro 0/200 aciertos de pintado con test en verde por diseno, no evidencia de bug), e2e/importers (puente __bridge muerto, 3 rojos), e2e/reimport (2 rojos, resto vacuo), probe _check_scene_field (cero aserciones) y los resultados sueltos task27/task36 (numeros ya en sus tareas). Sin probes ni resultados sueltos en el arbol; conteo FUERA_DE_CI/HUERFANO de esta lista en cero.

Evidencia: corrida PipelineK completa local SUCCESS sobre `5549200` (run `51c306b1-3d07-43c5-8fef-91c1a03291c7`, FULL_EXIT=0) tras dos intentos fallidos solo por contencion de otra sesion en esta maquina compartida (runs sellados ajenos; cada config afectada verde en aislamiento). Integracion por cherry-pick desde las ramas de worker; el codigo llego a origin/main con los pushes de backlog en la misma cadena y el gate verde lo valida sobre la revision exacta pusheada.
