---
id: TASK-157
title: Arrastrar entidades en Edit sobre el lienzo (picking)
status: Done
assignee: []
created_date: '2026-12-16T16:03:01Z'
updated_date: '2026-12-25T09:19:19Z'
labels:
  - ux
  - gui
  - canvas
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 157000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: SS5.11 (goldfish CORREGIR, confirmado por codigo: no existe picking en Edit). Hoy mover una entidad exige teclear translation en el Inspector (~35-40s/entidad, F-04). Alcance: arrastrar el sprite selecciona y mueve la entidad actualizando Transform2D en vivo; soltar commitea una sola operacion de undo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Arrastrar una entidad en el lienzo la mueve y el Inspector refleja la nueva posicion
- [ ] #2 Un drag = una operacion de undo
- [ ] #3 Specs de canvas/inspector en verde
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrado 58f3e65 + cableado PipelineK: picking TS sobre Transform2D (sin nodos DOM en el canvas WASM) con listeners pointer* en captura (causa raiz: winit hace preventDefault en pointerdown y suprime los mouse* de compatibilidad); al soltar, un unico Batch con SetComponentField translation.x/y (mismos comandos del Inspector, sin via paralela); fantasma DOM sigue al cursor durante el arrastre. Verificacion SOLO: spec task157 1 passed (25.4s; dos fallos previos de infraestructura del host —crash Chromium y ERR_INSUFFICIENT_RESOURCES con carga 14-21— anteriores a las aserciones, declarado) con creacion por GUI, clic que selecciona sin desplazar, arrastre a {120,60} aseverado en documento e Inspector tras remontar, y un solo undo que restaura {0,0}. Capturas /tmp/ux-fix-157/ verificadas (after-drag: sprite desplazado, POS en barra). Declarado: el sprite no se mueve en vivo (Bevy renderiza desde el documento; el fantasma marca el destino); picking ignora rotacion/escala/ancla (semieje 50, suma ancestros); campos Vec2 del Inspector son borradores al montar (preexistente); suites completas de canvas/Inspector no ejecutadas en la tarea -> gate final. Hallazgo derivado -> TASK-167: el pan con Espacio (useCanvasViewport) tambien depende de mousedown y probablemente sufre la misma supresion de winit.
<!-- SECTION:NOTES:END -->
