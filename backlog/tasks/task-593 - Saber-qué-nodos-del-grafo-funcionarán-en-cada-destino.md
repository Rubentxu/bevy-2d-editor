---
id: TASK-593
title: Saber qué nodos del grafo funcionarán en cada destino
status: Done
assignee: []
created_date: '2026-12-27T20:12:53Z'
updated_date: '2026-12-27T20:43:03Z'
labels: []
dependencies: []
priority: high
ordinal: 593000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
BR-01 · Derivar soporte por sensor, controlador y actuador del ejecutor real. Conservar IDs, versiones, enlaces y recetas actuales.
logic_catalog, logic_registry, game_plan y capability inventory
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-24, TASK-579, TASK-171, TASK-238
Logic-Bricks.md y plan de proyecto con un actuador sin ejecutor.
Fuente: Bevy-2D-R22-Rust.zip (BR-01), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Inventariar las cuatro recetas y cada destino, distinguiendo autoría, ejecución y evidencia.
- [ ] #2 Si falta un nodo, el plan señala escena, actor, nodo y destino antes de montar el paquete. Un grafo sin uso no bloquea otra escena.
- [ ] #3 Un nodo desconocido sobrevive al abrir y guardar sin fingir soporte.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
builtin_node_support() en logic_registry.rs (15 tipos × 4 destinos derivados del ejecutor real, espejo puro-datos guardado por test contra global_node_registry()) + scan en game_plan con sitios escena/actor/nodo/destino (mismo kind/code/reference, contrato intacto). Las 4 recetas inventariadas distinguiendo autoría/ejecución/evidencia: jump completo en los 4 destinos; health/coin/proximity no completan en ninguno (huecos BR-03/BR-04). Nodo desconocido sobrevive roundtrip sin fingir soporte; grafo sin uso no bloquea otra escena. Verificado supervisor: logic_destination_support 7/7. Commit 6e3718c. Rojo vecino declarado ajeno: game_plan lumi_campana escenas duplicadas por WIP de la otra sesión (reproducido en HEAD sin este diff).
<!-- SECTION:FINAL_SUMMARY:END -->
