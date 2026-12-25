---
id: TASK-111
title: >-
  Promover a CI specs existentes de temas, compacto, validacion, busqueda,
  codigo, schema e inspector
status: Done
assignee: []
created_date: '2026-12-14T22:20:43Z'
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
ordinal: 111000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 5.12: specs ya escritos fuera de CI: ux-themes (toggle light/dark), compact-mode (<1280), import-dialog, validation-center-v2, global-search-actions, code-editor, schema-authoring, inspector-multiselect, inspector-zones. Superficies PARCIAL/SIN_CUBRIR de la seccion 4.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cada spec promovido pasa dos ejecuciones consecutivas (rescatado antes si caia, con evidencia de la causa)
- [x] #2 Todos corren en CI en pasos nombrados integrados en origin/main
- [x] #3 Las superficies afectadas pasan a CUBIERTA en la matriz o quedan justificadas por escrito
<!-- AC:END -->

## Cierre (2026-12-15)

Promovidos y cableados como steps nombrados en la cohorte: ux-themes, compact-mode (endurecido: viewport antes de navegar), import-dialog, global-search-actions, code-editor (endurecido: apertura por Tools, normalizacion de envelopes Map, foco CM6), schema-authoring, inspector-multiselect, inspector-zones; validation-center-v2 quedo cubierto por el step persistence via su tag @persistence. Verdes 2x en el worker y dentro de la corrida consolidada. Las superficies pasan a CUBIERTA en la matriz del veredicto (TASK-99).

Evidencia: corrida PipelineK completa local SUCCESS sobre `5549200` (run `51c306b1-3d07-43c5-8fef-91c1a03291c7`, FULL_EXIT=0) tras dos intentos fallidos solo por contencion de otra sesion en esta maquina compartida (runs sellados ajenos; cada config afectada verde en aislamiento). Integracion por cherry-pick desde las ramas de worker; el codigo llego a origin/main con los pushes de backlog en la misma cadena y el gate verde lo valida sobre la revision exacta pusheada.
