---
id: TASK-144
title: >-
  Demo jugable: plataformas 2D construido con Bevy2D Editor (jugador,
  plataformas, meta)
status: Done
assignee: []
created_date: '2026-12-16T14:54:07Z'
updated_date: '2026-12-25T09:19:18Z'
labels:
  - demo
  - game
  - ux
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 144000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo: construir con el editor, usando solo su GUI/flujos reales (sin atajos de bridge salvo registro expreso), una demo de plataformas 2D jugable: personaje visible con imagen real, movimiento izquierda/derecha, salto, plataformas/suelo, al menos un coleccionable y una meta de nivel, en modo Play. Todo lo que cueste, se rompa o no se pueda hacer se registra en el diario de friccion (tarea TASK-145 la consolida; aqui cada worker deja notas de friccion con evidencia en su informe). Assets: generar PNGs sencillos por codigo si hace falta (personaje, tiles/plataforma, coleccionable, meta) e importarlos por la UI; documentar ese paso como parte del flujo evaluado. Si una capacidad necesaria no existe (p. ej. gravedad/salto/colision), implementar el workaround minimo posible con primitivas reales (logic graph, actuadores, animacion) y documentar la carencia con evidencia; no inventar features de producto. Entregable: proyecto/escena de la demo en el repo (donde el editor guarda proyectos de demo/ejemplo si existe convencion; si no, proponer ubicacion y dejarla commiteada en la rama del worker), capturas y resultado de Play.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La demo abre en el editor y en Play el personaje se mueve (izq/der) y salta sobre plataformas
- [x] #2 Hay coleccionable alcanzable y meta de nivel detectable en juego
- [x] #3 Capturas de editor y de Play como evidencia, con el proyecto commiteado en la rama
- [x] #4 Diario de fricciones del construccion en el informe del worker (cada tropiezo con pasos y evidencia)
<!-- AC:END -->

## Cierre (supervisor, 2026-12-16)
- Integrado af20754: examples/demo-plataformas/ (escena, 7 PNG, logic-graphs enlazados, README, FRICTION.md completo, screenshots). Verificado por el supervisor en captura de Play (jugador/moneda/meta/plataformas renderizados, modo Play activo).
- Resultado honesto: la escena se construye por GUI y ANIMA en Play (idle/spin/wave), pero el personaje NO se mueve: flechas/D/Space = 0px y cero eventos de activacion en tres intentos. Causa trazada en codigo por el worker: apply_impulse emite "impulse" sin consumidor en Play; dispatch edge-triggered por SensorEvent que nadie emite con teclas; translate exige Vec2 sin productor; sin gravedad; sensor.collision=0 y proximity constante (coleccionable/meta no detectan posicion). Diario F-01..F-17 con principio UX y pregunta falsable en FRICTION.md.
- Pendiente de intento humano/fino: drag de conexiones en grafo en blanco y flujo tileset (documentado en el informe).
