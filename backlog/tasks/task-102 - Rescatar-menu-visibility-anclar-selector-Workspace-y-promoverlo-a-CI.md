---
id: TASK-102
title: 'Rescatar menu-visibility: anclar selector Workspace y promoverlo a CI'
status: Done
assignee: []
created_date: '2026-12-14T22:19:50Z'
updated_date: '2026-12-25T09:19:14Z'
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
ordinal: 102000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 2.6: 45/51 pasan; 6 fallos identicos por strict mode violation: getByRole menuitem name:/Workspace/ casa 2 items del menu View en los 3 viewports (:117,:319). Es la unica cobertura 3-viewport de menus.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 menu-visibility 51/51 en los 3 viewports en dos ejecuciones consecutivas
- [x] #2 Selector por nombre exacto o regex anclado sin strict violations
- [x] #3 Corre en CI en un paso nombrado integrado en origin/main
<!-- AC:END -->

## Evidence

Integrado en origin/main via PR #302 (squash 8343ac3): selector del item Workspace anclado a nombre accesible real en menu-visibility.spec.ts (51/51 casos). Primer intento de CI rojo por un bug de producto ajeno a esta tarea (robo de foco del rAF de useDialogKeyboard al reabrir dialogos, TASK-42 F3), corregido en PR #303 (TASK-107); #302 rebaseado sobre ese main y verde 13/13. Worker verifico 51/51 dos veces en local.
