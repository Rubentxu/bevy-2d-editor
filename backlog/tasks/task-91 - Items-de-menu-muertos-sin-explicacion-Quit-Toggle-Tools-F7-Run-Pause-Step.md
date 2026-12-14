---
id: TASK-91
title: 'Items de menu muertos sin explicacion: Quit, Toggle Tools (F7), Run Pause/Step'
status: In Progress
assignee: []
created_date: '2026-12-14T03:57:04Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 91000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Re-recorrido final de journeys sobre main@3de818f (informe /tmp/ux-rewalk-final.md, friccion F-final-1): File->Quit (browser), View->Toggle Tools (F7) y Run->Pause/Step estan disabled:true hardcodeado en frontend/src/data/menus.ts (lineas 170, 247, 373-374) sin onClick ni explicacion, siempre deshabilitados. Contrasta con el patron honesto del propio menu (Undo/Redo y toggles se deshabilitan solo sin handler o sin disponibilidad real). La pausa real de animacion vive en la seccion de clip, no en Run. Decision por item: cablear si existe capacidad real (pausa del preview en Play; toggle de panel de herramientas si existe) con disponibilidad honesta en funcion del estado, o retirar el item si no hay capacidad (Quit en browser no tiene accion real). Sin items muertos permanentes sin explicacion en los menus File/View/Run.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Ningun item de File/View/Run esta permanentemente deshabilitado sin handler ni explicacion: cada item o ejecuta una accion real por UI o no existe
- [ ] #2 Si Pause/Step o Toggle Tools se cablean, su disponibilidad refleja el estado real (p. ej. Pause solo en Play) y la accion se demuestra por UI en un spec
- [ ] #3 Los items retirados no dejan referencias colgadas (handlers, testids ni specs que los exijan rotos); la regresion de menus focalizada queda en verde
<!-- AC:END -->
