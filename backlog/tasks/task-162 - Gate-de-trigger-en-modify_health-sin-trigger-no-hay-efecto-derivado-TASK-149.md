---
id: TASK-162
title: >-
  Gate de trigger en modify_health: sin trigger no hay efecto (derivado
  TASK-149)
status: Done
assignee: []
created_date: '2026-12-16T17:26:46Z'
updated_date: '2026-12-25T09:19:02Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 162000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo del spike TASK-149: el terminal modify_health (Crates editor-bevy, logic_evaluator.rs) no comprueba el trigger de activacion antes de emitir su salida, a diferencia de otros terminales. Un grafo puede disparar modify_health sin que la condicion que deberia gobernarlo se cumpla. Anade el mismo gate de trigger que aplican los terminales hermanos: sin trigger verdadero, el terminal no emite efecto alguno. Es un cambio pequeno y acotado a ese terminal y su test.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Sin trigger verdadero, modify_health no emite ningun efecto observable (test Rust que lo fija)
- [ ] #2 Con trigger verdadero, modify_health se comporta como hoy (sin regresion en el test existente)
- [ ] #3 cargo test focalizado del crate en verde SOLO bajo bld
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrado 5eca265 (1 fichero, logic_evaluator.rs): gate de trigger en actuator.modify_health copiado verbatim del hermano set_animation en submit_actuator_outputs_from_node (Action no vacio o Bool(true)); asi sensor.always->modify_health sigue disparando (AC2) y solo se cortan emisiones sin trigger verdadero. Defecto reproducido pre-fix (test_modify_health_untriggered_emits_nothing FAILED) y verde post-fix: 31 passed en logic_evaluator::integration_tests bajo bld rust, incluidos §T15 y gates de emit_signal/set_animation. Sin cambio en frontend: health_delta no tiene consumidor en Play (spike TASK-149 §3.6). Hallazgo derivado -> TASK-166: la rama hermana apply_impulse somete impulse siempre sin comprobar trigger (misma clase de defecto, fuera de whitelist aqui).
<!-- SECTION:NOTES:END -->
