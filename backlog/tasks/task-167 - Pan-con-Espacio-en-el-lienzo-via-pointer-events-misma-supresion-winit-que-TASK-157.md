---
id: TASK-167
title: >-
  Pan con Espacio en el lienzo via pointer events (misma supresion winit que
  TASK-157)
status: In Progress
assignee: []
created_date: '2026-12-16T17:54:50Z'
updated_date: '2026-12-16T17:55:11Z'
labels: []
dependencies: []
priority: medium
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
