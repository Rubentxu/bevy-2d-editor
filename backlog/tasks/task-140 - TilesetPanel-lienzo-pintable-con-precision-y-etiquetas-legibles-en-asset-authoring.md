---
id: TASK-140
title: >-
  TilesetPanel: lienzo pintable con precision y etiquetas legibles en
  asset-authoring
status: Done
assignee: []
created_date: '2026-12-16T13:26:16Z'
updated_date: '2026-12-25T09:19:17Z'
labels:
  - ux
  - gui
  - tiles
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 140000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Defecto TASK-137 D137-E (media): el lienzo de pintado se renderiza a ~302px para 50 celdas (~6px/celda) al final del scroll del dock; acertar una celda por clic es impracticable y las etiquetas de celda/botones van en azul palido casi ilegible (31-canvas-painted.png). El flujo completo funciona (crear tileset/capa, pintar, guardar) y el pintado por controles numericos mitiga, pero el lienzo por clic sigue siendo la via principal. Alcance: escala del lienzo (zoom o ancho completo del panel con scroll bien senalado, celda minima usable ~12px+), etiquetas de celda legibles (revisar que queda tras TASK-133). Verificar: pintar celda concreta por clic de forma fiable a 1920; captura antes/despues; specs de tileset en verde.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El lienzo permite pintar una celda concreta por clic de forma fiable (celda renderizada >=12px o zoom equivalente)
- [x] #2 Etiquetas de celda y botones legibles (contraste AA)
- [x] #3 Specs de tileset en verde
<!-- AC:END -->

## Cierre (supervisor, 2026-12-16)
- Integrado: 6a06967.
- Verificado en captura: lienzo 800px/16px por celda con zoom y scroll (raiz: reset global max-width:100% lo encogia). Pintado por clic (12,10) y esquina (49,49) verdes; specs tileset/task116 verdes (worker).
