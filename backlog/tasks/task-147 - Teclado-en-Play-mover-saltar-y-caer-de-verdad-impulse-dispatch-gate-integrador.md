---
id: TASK-147
title: >-
  Teclado en Play: mover, saltar y caer de verdad (impulse, dispatch, gate,
  integrador)
status: Done
assignee: []
created_date: '2026-12-16T16:01:49Z'
updated_date: '2026-12-25T09:19:02Z'
labels:
  - gameplay
  - logic
  - play
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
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

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrado ac846e7 (cherry-pick sobre base f51ec48 con resolucion aditiva de 2 conflictos: rama translation de TASK-164 y tests de metricas TASK-153 conviven con velocity_x/y e integrate_step de esta tarea en preview_runtime.rs; README de la demo toma el paso 3 con el texto nuevo). Las cinco causas implementadas y probadas: (a) consumidor impulse en actuator_bus.rs (Delta-v x650, arriba solo grounded); (b) productor emit_keyboard_sensor_events en logic_dispatch.rs (flanco subida emite, nivel mantiene dirty, bajada reevalua) recuperando SensorStateCache; (c) nodo actuator.set_velocity reutilizable + receta platformer_jump ampliada (flechas/A/D 220px/s) en builtin y copia de la demo; (d) gate busca el Action donde este, gather_input_values por puertos declarados, submit de apply_impulse gateado; (e) integrador en Play en preview_runtime.rs (gravedad 1400, caida max 900, aterrizaje AABB superior, suelo virtual con regla de pozo) + foco al canvas al entrar en Play. Verificacion: suite editor-bevy completa verde en el arbol fusionado (445 lib + integracion, 0 fallos, bajo bld rust) y fmt limpio; navegador del worker: pulsos 600ms = +44px, soltar = deriva 0, salto con subida 116px y aterrizaje; captura /tmp/ux-fix-147/07-jump-held.png verificada (jugador en el aire en Play). Specs task27 7/7, task81 2/2, logic-graph-rf 7/7 en el arbol del worker. Limites honestos declarados: Edit no integra (solo Play); sin colision lateral y pozos en bordes; mantener Space re-salta al aterrizar; set_velocity sin specs de campos en GUI (via receta); deteccion posicional moneda/meta sigue pendiente (TASK-161).
<!-- SECTION:NOTES:END -->
