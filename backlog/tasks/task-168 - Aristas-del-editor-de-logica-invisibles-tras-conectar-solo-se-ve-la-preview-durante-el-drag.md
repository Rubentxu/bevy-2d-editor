---
id: TASK-168
title: >-
  Aristas del editor de logica invisibles tras conectar (solo se ve la preview
  durante el drag)
status: In Progress
assignee: []
created_date: '2026-12-16T18:02:01Z'
updated_date: '2026-12-16T18:02:40Z'
labels: []
dependencies: []
priority: medium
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
