---
id: TASK-83
title: >-
  World Workspace inutilizable: sin crear/guardar mundo, sin anadir nivel ni
  conectar
status: Done
assignee: []
created_date: '2026-12-13T17:18:03Z'
updated_date: '2026-12-25T09:19:20Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:feature
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: feature
ordinal: 83000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Inventario 2026-12-13: el estado vacio manda crear/abrir mundo desde el menu pero el menu solo abre el workspace (callejon sin salida). createWorld/saveWorld/deleteWorld/removeLink existen solo como metodos gateway sin botones. Mover niveles muta memoria y nunca se guarda; conectar nunca se invoca desde el componente pese a hook listo; anadir nivel no tiene despacho (place_level solo mueve refs). Errores de load/place/connect tragados.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Crear un mundo desde la GUI (estado vacio o menu) y guardarlo con dirty visible
- [x] #2 Anadir un nivel (escena existente), conectar dos niveles y quitar el enlace, todo por GUI
- [x] #3 Guardar, recargar y comprobar que mundo, niveles y enlaces persisten; errores visibles con causa
<!-- AC:END -->


## Notas de implementacion

- **Merge**: PR #280 squash (`af89f38`) en `origin/main`. CI 13/13 tras rebase sobre el arreglo de foco de TASK-90 (#283) y resolucion del gate duplicado en ci.yml conservando el de TASK-82. Un intento de cohorte cayo en el flake F3 de TASK-42 (ajeno); el relanzamiento en solitario paso completo.
- **Contenido**: World Workspace usable de punta a punta. Nuevo export wasm `add_level_to_world_wasm` (la unica capacidad ausente de verdad; place solo movia refs), cableado en puente y gateway; crear/guardar/borrar mundo, anadir nivel, conectar y quitar enlaces por GUI con dirty visible y errores con causa en banner. Spec task83 (2 passed) y regresion world-workspace (9 passed) en local.
