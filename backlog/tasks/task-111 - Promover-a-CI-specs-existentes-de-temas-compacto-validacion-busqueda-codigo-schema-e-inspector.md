---
id: TASK-111
title: >-
  Promover a CI specs existentes de temas, compacto, validacion, busqueda,
  codigo, schema e inspector
status: In Progress
assignee: []
created_date: '2026-12-14T22:20:43Z'
labels:
  - ux
  - gui
  - tests
dependencies:
  - TASK-99
priority: medium
ordinal: 111000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 5.12: specs ya escritos fuera de CI: ux-themes (toggle light/dark), compact-mode (<1280), import-dialog, validation-center-v2, global-search-actions, code-editor, schema-authoring, inspector-multiselect, inspector-zones. Superficies PARCIAL/SIN_CUBRIR de la seccion 4.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cada spec promovido pasa dos ejecuciones consecutivas (rescatado antes si caia, con evidencia de la causa)
- [ ] #2 Todos corren en CI en pasos nombrados integrados en origin/main
- [ ] #3 Las superficies afectadas pasan a CUBIERTA en la matriz o quedan justificadas por escrito
<!-- AC:END -->


## Estado (2026-12-15)

Trabajo integrado en main local (`9481f70` rescates + `0e868c1` cableado de steps en `pipelines/ci/full.pipeline.kts`): ux-themes, compact-mode (endurecido), import-dialog, validation-center-v2 (via step persistence), global-search-actions, code-editor (endurecido), schema-authoring, inspector-multiselect e inspector-zones corren como steps nombrados, verdes 2x en el worktree del worker. Pendiente: verde de la corrida PipelineK consolidada en curso y push; el cierre se marca entonces.
