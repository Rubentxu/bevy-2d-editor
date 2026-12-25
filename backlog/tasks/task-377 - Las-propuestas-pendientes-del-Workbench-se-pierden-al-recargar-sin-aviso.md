---
id: TASK-377
title: Las propuestas pendientes del Workbench se pierden al recargar sin aviso
status: Done
assignee: []
created_date: '2026-12-24T22:16:02Z'
updated_date: '2026-12-25T09:19:52Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 377000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Re-auditoria UX final (punto 9 residual): la propuesta creada desde Gallery queda en sesion con badge Workbench 1, pero tras recargar la pagina Workbench dice No pending proposals sin aviso alguno: el usuario pierde trabajo de revision en silencio. Hay que determinar donde vive hoy el carril de propuestas pendientes en el navegador (memoria de sesion WASM vs persistido OPFS) y: si el persistido existe para propuestas nativas, que la de galeria use el mismo; si el carril es de sesion por diseno, declararlo visible en el Workbench (estado de sesion, se pierde al recargar) antes de aceptar trabajo. Nunca perdida silenciosa.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Tras recargar, la propuesta sigue presente o el Workbench avisa visiblemente de que las pendientes son de sesion
- [x] #2 El comportamiento declarado coincide en Gallery, Workbench y Playground (un solo carril, una sola verdad)
<!-- AC:END -->
