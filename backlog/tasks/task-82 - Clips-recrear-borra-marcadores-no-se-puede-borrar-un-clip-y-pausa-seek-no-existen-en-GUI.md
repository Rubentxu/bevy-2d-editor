---
id: TASK-82
title: >-
  Clips: recrear borra marcadores, no se puede borrar un clip y pausa/seek no
  existen en GUI
status: Done
assignee: []
created_date: '2026-12-13T17:17:59Z'
updated_date: '2026-12-25T09:19:20Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:feature
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: feature
ordinal: 82000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Inventario 2026-12-13: (a) handleCreate construye el clip sin markers y upserta por nombre: recrear con el mismo nombre borra los marcadores en silencio (pérdida de autoría). (b) No hay delete de clip en backend ni boton: la definicion queda para siempre en el select. (c) pause/seek/resume_animation_clip estan en el puente con cero callers y get_animation_state devuelve frame/elapsed/marcadores que la seccion no muestra. El menu Run Pause/Step sigue disabled (no hay pausa global en backend; la necesidad de usuario se cubre en la seccion de clip).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Recrear un clip existente conserva sus marcadores (o avisa antes de pisarlos), demostrado por UI
- [x] #2 Borrar un clip desde la seccion lo elimina del select, con aviso si alguna entidad lo tiene enlazado
- [x] #3 Play, Pause (frame congelado observable), Resume y seek por tiempo funcionan desde la seccion con estado frame/tiempo/ultimo marcador visible
<!-- AC:END -->


## Notas de implementacion

- **Merge**: PR #281 squash (`a91e272`) en `origin/main`. CI 13/13 tras rebase sobre el arreglo de TASK-90 (#283). Spec task82 (1 passed: recrear conserva marcadores, borrar enlazado avisa y limpia bindings, pausa congela frame exacto, seek por tiempo) y regresion task67 verde. Tests Rust de animation_clip verdes (18 passed).
