---
id: TASK-359
title: En panoramico, Save Undo y Redo quedan fuera de pantalla o tapados
status: In Progress
assignee: []
created_date: '2026-12-24T19:38:31Z'
updated_date: '2026-12-24T19:39:55Z'
labels:
  - ux
dependencies: []
priority: high
ordinal: 359000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido real a 1680px: la toolbar superior solo muestra menus, tema, Cmd+K y Play; Undo/Redo/Save/Load existen en DOM a 1x1 fuera de pantalla (undo-btn, save-btn) y el Save de contexto (mode-context-bar-save-btn) queda solapado por la cabecera OUTLINE. En estrecho (900px) la misma fila con Save si se ve. Hay que garantizar Save/Undo/Redo siempre visibles y sin solapes a cualquier ancho, y acceso explicado al dock inferior en estrecho (hoy Console/Problems no se ven en Scene ni Hierarchy sin explicacion).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 A 1680, 1280 y 900 px, Save, Undo y Redo son visibles y pulsables sin solapes
- [ ] #2 En estrecho el usuario puede mostrar el dock inferior desde un control visible
<!-- AC:END -->
