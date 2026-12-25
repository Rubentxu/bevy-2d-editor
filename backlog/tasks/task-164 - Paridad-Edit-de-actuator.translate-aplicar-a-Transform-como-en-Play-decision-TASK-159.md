---
id: TASK-164
title: >-
  Paridad Edit de actuator.translate: aplicar a Transform como en Play (decision
  TASK-159)
status: Done
assignee: []
created_date: '2026-12-16T17:28:59Z'
updated_date: '2026-12-25T09:19:02Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 164000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Derivado D-T3 del spike TASK-159: en modo Edit, el consumidor de actuator.translate diverge del de Play (hoy inferido en codigo hacia Velocity y no probado en ejecucion). Play asigna posicion absoluta a Transform (actuator_bus.rs). Alinear el camino Edit para que aplique a Transform con la misma semantica absoluta, con test Rust que lo ejecute (no solo inferencia). Depende de que TASK-163 estabilice la semantica trigger+x/y; si se solapa, coordinar el orden con el supervisor en vez de duplicar trabajo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En Edit, actuator.translate asigna la misma posicion absoluta x/y que en Play (test Rust ejecutado, no inferencia)
- [ ] #2 Ningun otro actuador cambia de comportamiento en Edit (tests del area en verde)
- [ ] #3 cargo test focalizado SOLO bajo bld en verde
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrado 15761de (preview_runtime.rs + tests): divergencia ejecutada y corregida. Play asignaba translation absoluto sobre Transform; Edit aplicaba todo Vec2/Float a Velocity sin mirar field. Ahora la rama field=='translation' en apply_actuator_outputs_in_preview asigna absoluto sobre Transform (Option<&mut Transform> en la query) con guard por entity_bits, misma semantica que Play; impulse y resto de campos intactos. Verificacion SOLO bajo bld rust: RED pre-fix (Transform quedaba en (10,10,0)), post-fix apply_actuator_outputs_in_preview 5/5, actuator_parity 5/5, lib actuator 6/6, fmt limpio. Declarado: TASK-163 aun no aterrizo (descriptor sigue vector:Vec2); el test siembra el bus y registra sensor.always->actuator.translate real (su Bool es no-op en ambos consumidores), documentado. Al integrar TASK-163 habra que revalidar este test con el nuevo puerto trigger.
<!-- SECTION:NOTES:END -->
