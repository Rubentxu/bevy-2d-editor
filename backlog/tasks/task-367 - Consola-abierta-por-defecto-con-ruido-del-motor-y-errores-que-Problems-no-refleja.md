---
id: TASK-367
title: >-
  Consola abierta por defecto con ruido del motor y errores que Problems no
  refleja
status: Done
assignee: []
created_date: '2026-12-24T19:39:38Z'
updated_date: '2026-12-25T09:19:51Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies:
  - TASK-341
priority: medium
type: task
ordinal: 367000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido real: el dock inferior abre en Console con logs de bridge, INFO/WARN de bevy_render y dos errores useLogicGraph refreshGraph failed No logic graph open en cada arranque, mientras Problems responde No problems found. Hay que arrancar con la consola colapsada o filtrada a errores de accion del usuario, y conectar los errores visibles de sesion con Problems para que no coexistan un error en consola y un limpio en Problems. Coordinar con TASK-341 (Output y badges) para no duplicar superficies.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El arranque no muestra ruido INFO/bevy_render por defecto en la consola
- [x] #2 Un error de sesion visible en consola tiene su reflejo en Problems
<!-- AC:END -->
