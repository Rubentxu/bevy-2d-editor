---
id: TASK-345
title: Workbench puede aprobar a ciegas cuando falla la carga de operaciones
status: In Progress
assignee: []
created_date: '2026-12-24T19:31:18Z'
updated_date: '2026-12-24T20:10:24Z'
labels:
  - ux
dependencies: []
priority: high
ordinal: 345000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
ChangeWorkbenchPanel.tsx:228 deja filas Op 1..N cuando get_pending_change_set_ops falla y Approve all nunca se deshabilita (linea 264) contradiciendo su propio comentario (linea 122); Apply selected sí se deshabilita. Hay que deshabilitar la aprobación sin contenido cargado, mostrar el error con reintento y no permitir aprobar operaciones que el usuario no ha podido ver.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Con carga fallida, Approve all y Apply selected están deshabilitados y se ve el error con opción de reintentar
- [ ] #2 Ningún camino aprueba un ChangeSet cuyas operaciones no se hayan renderizado
<!-- AC:END -->
