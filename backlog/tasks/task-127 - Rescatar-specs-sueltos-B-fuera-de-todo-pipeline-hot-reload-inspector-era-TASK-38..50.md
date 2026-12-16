---
id: TASK-127
title: >-
  Rescatar specs sueltos B fuera de todo pipeline (hot-reload, inspector, era
  TASK-38..50)
status: In Progress
assignee: []
created_date: '2026-12-16T03:11:20Z'
updated_date: '2026-12-16T06:48:10Z'
labels:
  - tests
  - gui
dependencies: []
priority: high
ordinal: 127000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Derivado del veredicto TASK-99 (matriz /tmp/coverage-matrix-final.md). Grupo B sin ejecutar en ningun pipeline: hot-reload-bus, hot-reload, inspector-logic-actions, inspector-logic-bindings, inspector-override, load-sample-real-loader, logic-recipe-picker, menu-controls, mode-headers, no-window-prompts, plugin-permission, project-asset-browser, rename-inline, rust-source-navigation, scene-component-authoring, scene-instance-placement, search-command-v2, selected-entity, status-bar-region, task38-opfs-interruption, task39-real-import, task41-canonical-game, task46-shared-uat-scenarios, task50-import-reimport, tileset, tour-completed-persistence, tutorial-walkthrough, useHotReloadStatus, world-workspace (verificar lista exacta contra la matriz). Procedimiento por spec: caracterizar con su config mas cercana en 2 ejecuciones; verde -> step propuesto; roto por patrones -> endurecer solo el spec; obsoleto -> borrado justificado; bug de producto -> registrar sin cablear. El supervisor cablea en full.pipeline.kts.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cada spec del grupo cableado con 2 verdes, borrado justificado, o fuera por bug de producto registrado
- [ ] #2 Ningun spec del grupo sin destino explicito
<!-- AC:END -->

## Evidencia de estado (supervisor, 2026-12-16)
- Worker de rescate activo en worktree aislado (30 specs del grupo B). Sin informe todavia.
