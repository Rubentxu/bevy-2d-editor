---
id: TASK-144
title: >-
  Demo jugable: plataformas 2D construido con Bevy2D Editor (jugador,
  plataformas, meta)
status: In Progress
assignee: []
created_date: '2026-12-16T14:54:07Z'
updated_date: '2026-12-16T14:54:26Z'
labels:
  - demo
  - game
  - ux
dependencies: []
priority: high
ordinal: 144000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo: construir con el editor, usando solo su GUI/flujos reales (sin atajos de bridge salvo registro expreso), una demo de plataformas 2D jugable: personaje visible con imagen real, movimiento izquierda/derecha, salto, plataformas/suelo, al menos un coleccionable y una meta de nivel, en modo Play. Todo lo que cueste, se rompa o no se pueda hacer se registra en el diario de friccion (tarea TASK-145 la consolida; aqui cada worker deja notas de friccion con evidencia en su informe). Assets: generar PNGs sencillos por codigo si hace falta (personaje, tiles/plataforma, coleccionable, meta) e importarlos por la UI; documentar ese paso como parte del flujo evaluado. Si una capacidad necesaria no existe (p. ej. gravedad/salto/colision), implementar el workaround minimo posible con primitivas reales (logic graph, actuadores, animacion) y documentar la carencia con evidencia; no inventar features de producto. Entregable: proyecto/escena de la demo en el repo (donde el editor guarda proyectos de demo/ejemplo si existe convencion; si no, proponer ubicacion y dejarla commiteada en la rama del worker), capturas y resultado de Play.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 La demo abre en el editor y en Play el personaje se mueve (izq/der) y salta sobre plataformas
- [ ] #2 Hay coleccionable alcanzable y meta de nivel detectable en juego
- [ ] #3 Capturas de editor y de Play como evidencia, con el proyecto commiteado en la rama
- [ ] #4 Diario de fricciones del construccion en el informe del worker (cada tropiezo con pasos y evidencia)
<!-- AC:END -->
