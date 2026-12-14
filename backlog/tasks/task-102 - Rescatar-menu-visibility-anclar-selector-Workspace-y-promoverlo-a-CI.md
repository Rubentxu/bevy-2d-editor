---
id: TASK-102
title: 'Rescatar menu-visibility: anclar selector Workspace y promoverlo a CI'
status: In Progress
assignee: []
created_date: '2026-12-14T22:19:50Z'
labels:
  - ux
  - gui
  - tests
dependencies:
  - TASK-99
priority: medium
ordinal: 102000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 2.6: 45/51 pasan; 6 fallos identicos por strict mode violation: getByRole menuitem name:/Workspace/ casa 2 items del menu View en los 3 viewports (:117,:319). Es la unica cobertura 3-viewport de menus.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 menu-visibility 51/51 en los 3 viewports en dos ejecuciones consecutivas
- [ ] #2 Selector por nombre exacto o regex anclado sin strict violations
- [ ] #3 Corre en CI en un paso nombrado integrado en origin/main
<!-- AC:END -->
