---
id: TASK-95
title: >-
  Command palette: no busca entidades/ficheros, Escape pierde el foco, Toggle
  Tileset sin efecto
status: Done
assignee: []
created_date: '2026-12-14T11:26:08Z'
updated_date: '2026-12-25T09:19:14Z'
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
ordinal: 95000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido UX ciclo 3 (B2, F4+F5+F6): la paleta ejecuta comandos por Ctrl+K pero no busca entidades ni ficheros (No matching commands), mientras Global Search si encuentra entidades (verificado). Escape en la paleta pierde el foco al BODY en vez de devolverlo al trigger. El comando Toggle Tileset no produce efecto visible en modo escena.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La paleta encuentra entidades (y ficheros si el contrato de busqueda lo soporta) y ejecutar el resultado navega/selecciona de verdad, demostrado por UI
- [x] #2 Escape cierra la paleta y el foco vuelve al elemento que la abrio, sin regresion bajo carga
- [x] #3 Toggle Tileset o produce el efecto visible prometido en modo escena o no se ofrece en ese modo (nada de comandos inertes)
<!-- AC:END -->

## Evidence

Integrado en origin/main via PR #293 (squash 28d43d9): la paleta reutiliza el indice de Global Search y la ejecucion compartida executeGlobalSearchResult (extraida de SearchTab a useGlobalSearch.ts); Escape y restauracion de foco via useDialogKeyboard existente; Toggle Tileset marcado paletteHidden (la entrada de catalogo se conserva para el seam __executeCommand; el pintado en si es TASK-96). Allowlist de window-surface-fitness ajustada al mover la llamada bridge a la hook compartida (precedente TASK-84). CI del PR: 13/13 checks SUCCESS, incluido el gate dedicado task95-command-palette.
