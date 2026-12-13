---
id: TASK-82
title: >-
  Clips: recrear borra marcadores, no se puede borrar un clip y pausa/seek no
  existen en GUI
status: In Progress
assignee: []
created_date: '2026-12-13T17:17:59Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 82000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Inventario 2026-12-13: (a) handleCreate construye el clip sin markers y upserta por nombre: recrear con el mismo nombre borra los marcadores en silencio (pérdida de autoría). (b) No hay delete de clip en backend ni boton: la definicion queda para siempre en el select. (c) pause/seek/resume_animation_clip estan en el puente con cero callers y get_animation_state devuelve frame/elapsed/marcadores que la seccion no muestra. El menu Run Pause/Step sigue disabled (no hay pausa global en backend; la necesidad de usuario se cubre en la seccion de clip).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Recrear un clip existente conserva sus marcadores (o avisa antes de pisarlos), demostrado por UI
- [ ] #2 Borrar un clip desde la seccion lo elimina del select, con aviso si alguna entidad lo tiene enlazado
- [ ] #3 Play, Pause (frame congelado observable), Resume y seek por tiempo funcionan desde la seccion con estado frame/tiempo/ultimo marcador visible
<!-- AC:END -->
