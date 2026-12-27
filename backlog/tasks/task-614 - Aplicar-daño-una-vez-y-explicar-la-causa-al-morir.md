---
id: TASK-614
title: Aplicar daño una vez y explicar la causa al morir
status: Done
assignee: []
created_date: '2026-12-27T20:15:54Z'
updated_date: '2026-12-27T22:48:48Z'
labels: []
dependencies:
  - TASK-613
priority: high
ordinal: 614000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
BR-04 · Resolver daño, inmunidad si está declarada y resultado en una única fase. No crear un marcador alternativo.
health_damage, actuadores de salud y MatchOutcome
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-579, TASK-203
Caso de daño sostenido, enemigo y salida simultáneos.
Fuente: Bevy-2D-R22-Rust.zip (BR-04), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 La receta health modifica el actor correcto y respeta su política de contacto mantenido.
- [ ] #2 Salud cero emite una sola derrota, incluso al coincidir con meta. Reintento restaura salud.
- [ ] #3 Inspector y agente ven el mismo motivo y tick.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Daño una sola vez y derrota única con motivo+tick, sin marcador alternativo: Health::apply_delta (clamp, inmunidad declarada, rechazo no-finito) con desenlace único LoseHealth en la precedencia hazard→enemy→fall→health→goal; el evaluador aplica el primer delta superviviente por actor/tick (contacto sostenido no reaplica) y el bus de preview un daño por actor/drenaje; captura/restauración de la pool en InitialEntity (reintento restaura). RED previo: 5 health_delta por contacto sostenido y ningún consumidor aplicaba el delta. Verde: actor correcto (hazard ajeno no toca), inmunidad con ventana y expiración, salud cero = una sola lose_health aun coincidiendo con meta, Inspector y RESULT agéntico con el mismo motivo+tick (mismo MatchState). Verificado supervisor: health_defeat 6/6. Commit f22a228 (incluye toques mínimos declarados de consumo en play-window/play-scene/evaluador/preview post-626). NOT_RUN: gates PipelineK, Play WASM en navegador y ventana con display; ruta Edit de preview sin consumir health_delta (vía Play por bus sí); tipo TS sin declarar match_outcome_tick (el JSON ya lo transporta); suite Forest (fichero sucio por otra sesión).
<!-- SECTION:FINAL_SUMMARY:END -->
