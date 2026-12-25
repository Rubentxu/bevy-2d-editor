---
id: TASK-166
title: >-
  Gate de trigger en apply_impulse: sin trigger no se somete impulse (derivado
  TASK-162)
status: Done
assignee: []
created_date: '2026-12-16T17:31:38Z'
updated_date: '2026-12-25T09:19:02Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 166000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo de TASK-162: en submit_actuator_outputs_from_node (crates/editor-bevy/src/logic_evaluator.rs) la rama actuator.apply_impulse somete su salida impulse incondicionalmente, sin comprobar el trigger, a diferencia de set_animation/modify_health (ya gateados) y emit_signal. Con el consumidor de Play de TASK-147 aterrizando, un impulse sin trigger verdadero moveria al jugador sin que la condicion gobernante se cumpla. Aplicar el mismo patron de gate exacto de los hermanos (Action no vacio o Bool(true)) a la rama apply_impulse, con test que fije que sin trigger no se somete impulse y que con trigger el comportamiento actual se conserva. Coordinar orden con TASK-147 si ambos tocan la misma funcion: aplicar sobre el arbol ya integrado, no en paralelo sobre la misma rama de submit.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Sin trigger verdadero (Action vacio, sin salida o Bool(false)), apply_impulse no somete impulse al bus (test Rust que lo fija)
- [ ] #2 Con trigger verdadero, apply_impulse somete el mismo impulse que hoy (sin regresion en tests existentes del area)
- [ ] #3 cargo test focalizado del crate en verde SOLO bajo bld
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cerrada como cubierta por TASK-147 integrada (ac846e7): la rama actuator.apply_impulse de submit_actuator_outputs_from_node ya exige trigger disparado (Action no vacio o Bool(true), mismo patron que set_animation/modify_health) con comentario TASK-147 (d) en logic_evaluator.rs:376, y el test test_jump_chain_impulse_only_when_space_held (§2679) fija que sin Space no se somete impulse. Suite completa de editor-bevy verde en el arbol fusionado (445 lib, 0 fallos). Sin trabajo adicional.
<!-- SECTION:NOTES:END -->
