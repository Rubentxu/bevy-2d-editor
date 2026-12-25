---
id: TASK-339
title: >-
  EditorSession: puertos por dominio con estado propio (segunda parte de
  TASK-282)
status: Done
assignee: []
created_date: '2026-12-24T19:30:18Z'
updated_date: '2026-12-25T09:19:47Z'
labels:
  - audit-2026-12-r2
  - architecture
  - area:architecture
  - clase:enhancement
  - oleada:audit-r2
milestone: m-12
dependencies: []
references:
  - crates/editor-application/src/session.rs
priority: low
type: enhancement
ordinal: 339000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
TASK-282 partió el puerto, pero el estado sigue en un agregado: crates/editor-application/src/session.rs:546 concentra unas 96 pub fn y los sub-puertos de :1289-1310 son pass-through 1:1. Añadir un campo de sesión obliga a tocar el agregado, todos los sub-puertos y sus tests. No es una regresión: es la deuda que la auditoría de arquitectura ya marcó y el evolutivo no cerró.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 #1 Cada dominio (scene, asset, logic, runtime) posee su estado y su puerto; EditorSession solo compone
- [x] #2 #2 Cambiar el estado de un dominio no requiere editar los otros puertos (demostrado con un cambio de ejemplo)
- [x] #3 #3 tools/archcheck registra la caída de acoplamiento y la suite de aplicación sigue en verde
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: 14 tests de sesion en verde sobre 80461ec; 4 dominios con estado y puerto propios, EditorSession solo compone; cambio de ejemplo (anillo de activacion en LogicDomain) sin tocar otros puertos; archcheck C1 registra la division. Los metodos inherent de compatibilidad quedan delegando (retirarlos romperia consumidores; deuda declarada). Suite editor-bevy no corrida (solo cargo check).
<!-- SECTION:FINAL_SUMMARY:END -->
