---
id: TASK-105
title: Rescatar auto-layer reescribiendo la entrada por menu en asset-authoring
status: Done
assignee: []
created_date: '2026-12-14T22:20:03Z'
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
ordinal: 105000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 2.1: 1/6. El spec busca data-testid auto-layer-panel-btn que ya no existe en src; la entrada actual es el item de menu Auto Layer Panel (src/data/menus.ts:356) y el panel solo monta en modo asset-authoring (useAppModeController.tsx:415-431).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 auto-layer en verde en dos ejecuciones consecutivas entrando por el menu real en asset-authoring
- [x] #2 Ejerce el panel completo (no solo visibilidad del boton)
- [x] #3 Corre en CI en un paso nombrado integrado en origin/main
<!-- AC:END -->

## Evidence

Integrado en origin/main via PR #301 (squash 9e16027): la entrada de auto-layer entra por el menu Tools real en la vista de autoria de assets. CI 13/13 en verde; worker verifico el gate dos veces en local.
