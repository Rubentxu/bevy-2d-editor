---
id: TASK-83
title: >-
  World Workspace inutilizable: sin crear/guardar mundo, sin anadir nivel ni
  conectar
status: In Progress
assignee: []
created_date: '2026-12-13T17:18:03Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 83000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Inventario 2026-12-13: el estado vacio manda crear/abrir mundo desde el menu pero el menu solo abre el workspace (callejon sin salida). createWorld/saveWorld/deleteWorld/removeLink existen solo como metodos gateway sin botones. Mover niveles muta memoria y nunca se guarda; conectar nunca se invoca desde el componente pese a hook listo; anadir nivel no tiene despacho (place_level solo mueve refs). Errores de load/place/connect tragados.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Crear un mundo desde la GUI (estado vacio o menu) y guardarlo con dirty visible
- [ ] #2 Anadir un nivel (escena existente), conectar dos niveles y quitar el enlace, todo por GUI
- [ ] #3 Guardar, recargar y comprobar que mundo, niveles y enlaces persisten; errores visibles con causa
<!-- AC:END -->
