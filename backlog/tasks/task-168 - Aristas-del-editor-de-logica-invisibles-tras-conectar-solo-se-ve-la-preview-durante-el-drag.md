---
id: TASK-168
title: >-
  Aristas del editor de logica invisibles tras conectar (solo se ve la preview
  durante el drag)
status: Done
assignee: []
created_date: '2026-12-16T18:02:01Z'
updated_date: '2026-12-25T09:19:07Z'
labels:
  - area:rust
  - clase:feature
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: feature
ordinal: 168000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Observacion de TASK-165 (verificada en sus capturas y en las de TASK-163/156): durante el arrastre la linea de conexion se ve entre handles, pero tras soltar el trazo de la arista persistida no se distingue en el lienzo, aunque el DOM contiene .react-flow__edge y get_logic_graph asevera la arista con endpoints correctos. Reproducir primero en la GUI actual (abrir un grafo con conexiones, p. ej. la demo via TASK-148/156, y mirar si las aristas se ven); determinar la causa (estilo/color de la arista persistida, z-index bajo nodos, grosor, tema) en el componente de aristas/ReactFlow y corregirla con el minimo cambio visual, sin tocar la semantica de conexion. Si al reproducir las aristas SI se ven, cerrar con esa evidencia y sin cambio.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Reproduccion ejecutada con captura: las aristas persistidas se ven o no entre nodos en el editor de logica actual
- [ ] #2 Si habia defecto, tras el arreglo una captura muestra las aristas persistidas visibles entre nodos y la spec task165 sigue verde SOLO bajo bld e2e
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrado d6c9a83 + cableado PipelineK: veredicto reproducido peor de lo sospechado — las aristas persistidas no se pintaban en absoluto (fila de pixeles entre handles = fondo puro (245,245,245) tras soltar y tras reload, 0 pixeles de trazo, aunque .react-flow__edge existia en DOM con geometria 116x14). Causa doble: (1) XYFlow 12.11.3 renderiza un svg pelado sin tamano por arista y el reset global svg{max-width:100%} de styles/reset.css:24 capaba su ancho usado a 0 (forzar atributos width/height tampoco pintaba: gana el CSS); la preview de drag si se veia porque su SVG lleva tamano de pane explicito. (2) Sin estilo propio aplicaba el default XYFlow #b1b1b7 a 1px sobre pane #f5f5f5. Arreglo solo de presentacion: .react-flow__edges inset:0 y su svg width/height 100% max-width none (styles.css, solo reglas de aristas) + trazo persistido #555555 2px en LogicGraphEditor con connectionLineStyle igual para que soltar no cambie la linea. Verificacion SOLO bajo bld e2e: spec 168 roja antes (stroke ancho 1 rgb(177,177,183)) y verde despues (rgb(85,85,85) ancho 2, 320 pixeles pintados tras soltar y tras reload); regresion task165 verde. Capturas /tmp/ux-fix-168/ verificadas. Declarado: varias corridas intermedias murieron por saturacion del host antes de aserciones; las finales pasaron a la primera tras drenar. Sin cambio de semantica ni de modelo de datos.
<!-- SECTION:NOTES:END -->
