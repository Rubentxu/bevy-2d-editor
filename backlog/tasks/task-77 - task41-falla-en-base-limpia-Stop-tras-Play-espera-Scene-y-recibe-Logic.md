---
id: TASK-77
title: 'task41 falla en base limpia: Stop tras Play espera Scene y recibe Logic'
status: Done
assignee: []
created_date: '2026-12-13T13:09:23Z'
updated_date: '2026-12-25T09:19:12Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 77000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo de TASK-74 con evidencia: el spec task41-canonical-game (config full) falla en la linea 277 tanto con el cambio de TASK-74 como sin el (verificado con stash sobre base limpia aadefdb, misma linea y mensaje): tras Play/Stop espera modo Scene y recibe Logic. Posible choque entre la expectativa del spec y la semantica de TASK-28 (volver al documento/modo previo). Es preexistente y no entra en la cohorte smoke; hay que decidir si manda el spec o el comportamiento y dejar la suite full en verde.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 task41-canonical-game pasa en la config full en flujo limpio
- [x] #2 La semantica de retorno tras Stop queda documentada en el spec (Scene fijo o documento previo) y el comportamiento la cumple
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-13, TASK-77)**: manda el comportamiento (TASK-28); el spec quedo obsoleto. Evidencia: el spec nacio en 2622e46 (TASK-41) cuando handleTogglePlay forzaba Scene al detener; TASK-28 (645ccc4, posterior el mismo dia) cambio la semantica deliberadamente (AC3: play is a mode, not a document — Stop returns to the pre-play document; documentModeBeforePlay + retorno en useSceneHandlers, con spec propio asertando «Stop returns to the asset document (not hardcoded scene)»). TASK-74 no toco el destino de Stop. Cambio solo en el spec: tras Stop se espera Logic (documentado) y la vuelta a Scene usa el Back visible de TASK-74; ninguna otra asercion debilitada. Sin cambios de producto.
- **Evidencia**: task41-canonical-game verde en config full (1 passed, 1,1 min); tsc/eslint/prettier limpios sobre el spec. CI 13/13 en PR #274.
- **Merge**: PR #274 squash (`3d9568e`) en `origin/main`.
