---
id: TASK-163
title: >-
  actuator.translate utilizable: puerto trigger, campos x/y GUI y submit gateado
  (decision TASK-159)
status: In Progress
assignee: []
created_date: '2026-12-16T17:28:48Z'
updated_date: '2026-12-16T17:40:33Z'
labels: []
dependencies: []
priority: medium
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
