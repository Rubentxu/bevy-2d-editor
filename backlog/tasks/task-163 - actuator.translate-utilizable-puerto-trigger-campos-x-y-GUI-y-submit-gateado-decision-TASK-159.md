---
id: TASK-163
title: >-
  actuator.translate utilizable: puerto trigger, campos x/y GUI y submit gateado
  (decision TASK-159)
status: Done
assignee: []
created_date: '2026-12-16T17:28:48Z'
updated_date: '2026-12-25T09:19:02Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 163000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Implementa la decision del spike TASK-159 (examples/demo-plataformas/feedback/spike-translate-task159.md): el puerto vector:Vec2 de actuator.translate pasa a trigger:Action; el Vec2 se deriva en el submit desde campos escalares x/y del propio nodo, gateado por trigger disparado (patron apply_impulse/set_animation existente). Semantica: posicion absoluta destino asignada una vez por evaluacion (consumidor Play actuator_bus.rs ya asigna absoluto; no delta). Sin sensor Vec2 nuevo y sin kind Vec2 en frontend: dos specs number reutilizan siembra, render y SetNodeField existentes. Reescribir el test T12 que fija el comportamiento actual (desconectado emite Vec2{0,0}) segun los criterios F1-F8 del informe. Incluye el campo x/y en la GUI del editor de logica (logicNodeFields y su render). No tocar la ruta de drag (ya funciona, ver TASK-165 para su spec fresca).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 actuator.translate expone puerto trigger:Action y campos escalares x/y editables desde la GUI del editor de logica
- [ ] #2 Con trigger disparado, el submit asigna la posicion absoluta (x,y) del nodo una vez por evaluacion; sin trigger no emite desplazamiento (criterios F1-F8 del informe spike-translate-task159.md)
- [ ] #3 always->translate ya no produce el Bool(true) inutil actual: o valida en rojo con diagnostico o se comporta segun F6 del informe
- [ ] #4 Tests Rust del area (incl. T12 reescrito) y spec GUI focalizada en verde SOLO bajo bld
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrado e318b51 + cableado PipelineK: actuator.translate con puerto trigger:Action (done:Action), Vec2 derivado en submit desde campos escalares x/y gateado por trigger (patron set_animation verbatim), semantica absoluta idempotente sin tocar consumidores. Criterios F del spike TASK-159: F1 validacion (key_pressed valida 0 issues; always.tick -> 1 InvalidPortType como prescribe el informe), F2 bus (disparado emite Vec2{x,y} con entity_bits correcto; sin disparo/desconectado emite 0, nunca (0,0)), F3 Play (10,10)->(120,-40) sin acumular en reevaluacion, F4 Edit realineado y verde 5/5 (TASK-164), F5 campos GUI number x/y con siembra 0/0, persistencia SetNodeField y error visible sin despacho, F6 drag pressed->trigger aseverado en spec GUI, F7 sin regresiones (T12 reescrito, logic_evaluator 60/60, recetas 5/5, paridad 5/5, fmt limpio). Cadena always->translate: valida en rojo pero Bool(true) dispara el Vec2 desde x/y; ya no emite Bool(true) inutil. display_name 'Translate'->'Set Position' (node_type_id intacto). Verificacion SOLO bajo bld: pre-fix 0/4 contra codigo viejo; post-fix Rust task163_translate_trigger 4/4 y GUI 1 passed (1.8m) con xy-saved {120,-40}, conexion y persistencia tras reload aseveradas. Captura /tmp/ux-fix-163/task163-connected.png verificada. Declarado: el efecto en Play de navegador se prueba en Rust sobre el consumidor real (F3), no en la spec GUI (sin patron bridge para leer Transform en Play); F8 es falsacion UAT por definicion, pendiente de persona usuaria. La spec fresca formal de drag sigue siendo TASK-165 (la de esta tarea prueba el camino de autoría conectado).
<!-- SECTION:NOTES:END -->
