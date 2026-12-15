---
id: TASK-113
title: >-
  Decidir y ejecutar el destino de configs task27/task43, tests/e2e y el probe
  _check_scene_field
status: In Progress
assignee: []
created_date: '2026-12-14T22:21:05Z'
labels:
  - ux
  - gui
  - tests
dependencies:
  - TASK-99
priority: medium
ordinal: 113000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Secciones 1 y 5.13/5.14: playwright.task27.config.ts y playwright.task43.config.ts existen pero CI nunca los invoca; 3 specs en frontend/tests/e2e/ (importers, logic-graph-rf, reimport) sin ninguna config que los recoja (el smoke los ignora); _check_scene_field.spec.ts probe huerfano; resultados sueltos task27-active-document-results.md y task36-virtualization-results.md en el arbol.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cada config/spec/probe queda cableado a CI en verde o borrado con justificacion registrada en la tarea
- [ ] #2 Sin resultados sueltos ni probes huerfanos en el arbol
- [ ] #3 Conteo FUERA_DE_CI y HUERFANO de la matriz en cero al cerrar esta y sus hermanas
<!-- AC:END -->


## Estado (2026-12-15)

Worker asignado en worktree aislado (destino de configs task27/task43, tests/e2e y probe _check_scene_field).
