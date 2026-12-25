---
id: TASK-341
title: Pestaña Output vacía y badges del dock siempre a cero
status: Done
assignee: []
created_date: '2026-12-24T19:30:42Z'
updated_date: '2026-12-25T09:19:49Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 341000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
OutputTab muestra will appear here in v0.81 (frontend/src/components/OutputTab.tsx:5) montada en BottomDock.tsx:72, y los 6 badges del dock tienen count 0 hardcodeado (BottomDock.tsx:64) mientras Problems/Workbench calculan conteos que nunca llegan a la tira. Decidir y ejecutar: conectar la salida real del bridge/sesión a Output con estado vacío honesto, o retirar la pestaña; y pasar conteos reales a los badges (problemas y pendientes de aprobación) con cero solo cuando sea verdad.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La pestaña Output muestra contenido real (mensajes de sesión/bridge) o deja de existir en el dock; ningún texto promete una versión futura
- [x] #2 Los badges de Problems y Workbench muestran el conteo real y 0 solo con la lista vacía verificable
- [x] #3 Test Playwright focal: con un problema generado el badge refleja el conteo y la pestaña lo lista
<!-- AC:END -->
