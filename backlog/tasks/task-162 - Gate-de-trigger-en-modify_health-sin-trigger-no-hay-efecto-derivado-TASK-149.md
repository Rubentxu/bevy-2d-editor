---
id: TASK-162
title: >-
  Gate de trigger en modify_health: sin trigger no hay efecto (derivado
  TASK-149)
status: In Progress
assignee: []
created_date: '2026-12-16T17:26:46Z'
updated_date: '2026-12-16T17:27:02Z'
labels: []
dependencies: []
priority: medium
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
