---
id: TASK-167
title: >-
  Pan con Espacio en el lienzo via pointer events (misma supresion winit que
  TASK-157)
status: Done
assignee: []
created_date: '2026-12-16T17:54:50Z'
updated_date: '2026-12-25T09:19:02Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 167000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo adyacente de TASK-157: el pan con Espacio de useCanvasViewport escucha mousedown, y winit hace preventDefault en pointerdown suprimiendo los eventos mouse* de compatibilidad sobre el canvas WASM (causa raiz probada en TASK-157, resuelta alli con listeners pointer* en captura). Reproducir primero si Espacio+arrastre panifica de verdad sobre el lienzo en la GUI actual; si no funciona, migrar el pan a pointer events con el mismo patron que CanvasEntityDrag (captura, delegacion en window si hace falta). Si funciona, cerrar con la evidencia de la reproduccion y sin cambio de codigo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Reproduccion ejecutada: Espacio+arrastre sobre el lienzo panifica (o se demuestra que ya panifica, con captura)
- [ ] #2 Si se migra a pointer events, la spec focalizada del pan pasa SOLO bajo bld e2e y el drag de entidades de TASK-157 sigue verde
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrado 1d33346 + cableado PipelineK: pan roto reproducido (Espacio keydown llega, panReady=true, pero mousedown/mousemove suprimidos por el preventDefault de winit; pan quedaba {0,0} tras arrastre +120/+80) y corregido solo en useCanvasViewport.ts con pointerdown/move/up/cancel delegados en window en captura re-resolviendo .canvas-container vivo (patron TASK-157), wheel de zoom delegado igual con guarda closest(.canvas-container). Verificacion SOLO bajo bld e2e: spec task167 1 passed (pan {120,80} aseverado, control negativo sin Espacio no panifica); regresion task157 1 passed (drag y undo intactos). Captura /tmp/ux-fix-167/after-pan.png verificada. Declarado: pan con boton central migrado sin asercion dedicada en la spec (solo Espacio); primera corrida murio por infraestructura de entorno (WASM fuera de raiz Vite), repetida en verde.
<!-- SECTION:NOTES:END -->
