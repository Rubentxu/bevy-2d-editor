---
id: TASK-127
title: >-
  Rescatar specs sueltos B fuera de todo pipeline (hot-reload, inspector, era
  TASK-38..50)
status: Done
assignee: []
created_date: '2026-12-16T03:11:20Z'
updated_date: '2026-12-25T09:19:16Z'
labels:
  - tests
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 127000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Derivado del veredicto TASK-99 (matriz /tmp/coverage-matrix-final.md). Grupo B sin ejecutar en ningun pipeline: hot-reload-bus, hot-reload, inspector-logic-actions, inspector-logic-bindings, inspector-override, load-sample-real-loader, logic-recipe-picker, menu-controls, mode-headers, no-window-prompts, plugin-permission, project-asset-browser, rename-inline, rust-source-navigation, scene-component-authoring, scene-instance-placement, search-command-v2, selected-entity, status-bar-region, task38-opfs-interruption, task39-real-import, task41-canonical-game, task46-shared-uat-scenarios, task50-import-reimport, tileset, tour-completed-persistence, tutorial-walkthrough, useHotReloadStatus, world-workspace (verificar lista exacta contra la matriz). Procedimiento por spec: caracterizar con su config mas cercana en 2 ejecuciones; verde -> step propuesto; roto por patrones -> endurecer solo el spec; obsoleto -> borrado justificado; bug de producto -> registrar sin cablear. El supervisor cablea en full.pipeline.kts.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cada spec del grupo cableado con 2 verdes, borrado justificado, o fuera por bug de producto registrado
- [x] #2 Ningun spec del grupo sin destino explicito
<!-- AC:END -->

## Evidencia de estado (supervisor, 2026-12-16)
- Worker de rescate activo en worktree aislado (30 specs del grupo B). Sin informe todavia.

## Cierre (supervisor, 2026-12-16)
- Cableado: 2 steps en full.pipeline.kts (commit 5eddc37): @domain 13 specs, @full 17 specs.
- Verificacion en el arbol final: @domain 77 passed, @full 68 passed + 1 skipped, en solitario con los comandos exactos del pipeline. Mas 2 verdes por spec del worker.
- Nota de entorno: gate completo no verde bajo carga externa (ver TASK-99); steps de esta tarea verdes en solitario.
