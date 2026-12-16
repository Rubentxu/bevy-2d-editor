---
id: TASK-164
title: >-
  Paridad Edit de actuator.translate: aplicar a Transform como en Play (decision
  TASK-159)
status: In Progress
assignee: []
created_date: '2026-12-16T17:28:59Z'
updated_date: '2026-12-16T17:32:15Z'
labels: []
dependencies: []
priority: medium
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
