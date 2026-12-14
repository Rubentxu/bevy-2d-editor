---
id: TASK-92
title: Undo desde el menu Edit no revierte el documento (Ctrl+Z si funciona)
status: In Progress
assignee: []
created_date: '2026-12-14T11:25:56Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 92000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido UX ciclo 3 /tmp/ux-walkthrough-3.md (B3, F1): los atajos Ctrl+Z/Ctrl+Y funcionan al instante y los estados del menu Undo/Redo son honestos, pero el clic en Undo del menu Edit no revierte el documento (muestreado 8 s sin cambio; solo limpia la seleccion y suma 1 al log). Reproducido en 5 sesiones, con WASM rancio y fresco recompilado desde a1a4b51. Es el hallazgo principal del ciclo: una accion principal de edicion visible no hace lo que promete.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Clic en Undo del menu Edit revierte el ultimo cambio observable en canvas/inspector sin atajo de teclado, verificado por UI en un spec
- [ ] #2 Redo desde menu rehace el cambio deshecho por el propio menu, con disponibilidad honesta de ambos items segun la pila
- [ ] #3 Ctrl+Z/Ctrl+Y siguen funcionando y la regresion de menus focalizada queda en verde
<!-- AC:END -->
