---
id: TASK-147
title: >-
  Teclado en Play: mover, saltar y caer de verdad (impulse, dispatch, gate,
  integrador)
status: In Progress
assignee: []
created_date: '2026-12-16T16:01:49Z'
updated_date: '2026-12-16T16:58:07Z'
labels:
  - gameplay
  - logic
  - play
dependencies: []
priority: high
ordinal: 147000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: demo TASK-144/145 + revision goldfish (examples/demo-plataformas/feedback/). En Play ninguna tecla mueve ni hace saltar. Causas (a) apply_impulse emite campo impulse sin brazo en apply_actuator_outputs; (b) nadie emite SensorEvent al pulsar teclas (despacho edge-triggered vacio); (c) la receta platformer_jump solo escucha Space, sin grafo lateral; (d) NUEVA goldfish: controller.gate lee trigger de inputs[1] pero la receta cablea un borde, siempre vacio (logic_evaluator.rs:900; hoy tapado porque el submit no comprueba trigger :354); (e) sin integrador/gravedad/despacho continuo el hold no desplaza fotograma a fotograma. Incluye foco inicial al canvas en Play (Space no debe salir de Play por boton enfocado). Criterio: hold de flecha mueve frame a frame, Space salta y el personaje cae; demo-plataformas jugable con teclado.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En Play, mantener flecha/D desplaza al jugador de forma continua y soltar lo detiene
- [ ] #2 Space salta solo con el jugador apoyado (gate correcto) y luego cae por gravedad
- [ ] #3 Space recien entrado en Play no sale de Play por el foco del boton
- [ ] #4 La demo-plataformas se completa con teclado (moneda si aplica) y specs de logica en verde
<!-- AC:END -->
