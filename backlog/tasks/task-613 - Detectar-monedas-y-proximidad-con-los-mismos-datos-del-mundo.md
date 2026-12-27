---
id: TASK-613
title: Detectar monedas y proximidad con los mismos datos del mundo
status: Done
assignee: []
created_date: '2026-12-27T20:15:46Z'
updated_date: '2026-12-27T22:32:11Z'
labels: []
dependencies:
  - TASK-612
priority: high
ordinal: 613000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
BR-03 · Dar a las recetas coin y proximity las posiciones y límites correctos por paso. Mantener etiquetas antiguas con resolución explícita y avisar de ambigüedad.
sensores espaciales, instantánea por paso y señales
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-579, TASK-229
Fixtures de las recetas y replay de cruce rápido.
Fuente: Bevy-2D-R22-Rust.zip (BR-03), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Probar fuera, borde, dentro y salida con ambas recetas en los tres destinos.
- [ ] #2 Registrar actor, emisor y tick. Una activación de moneda no suma dos veces al convivir con Pickup.
- [ ] #3 Mantener el contrato de proximidad existente y señalar objetivos ambiguos de forma reproducible.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Monedas y proximidad usan la posición/límites por paso del productor compartido (positional_sensors: AABB del mundo una vez por paso, bordes disparados, ambiguos y cajas del paso anterior para barrido, tick de MatchState) registrado en preview, harness y Player antes de la evaluación compartida de TASK-612; el evaluador solo gana una variante con sensores que abre señales en el borde ascendente. RED previo: harness/Player evaluaban con snapshot None (sensores inertes). Verde: cinta idéntica fuera/borde/dentro/salida y cruce rápido barrido en los tres destinos; SensorActivationLog registra tick/actor/emisor/nodo/señal (activaciones en ticks 2,7,9 en los tres); Pickup+coin suma una sola vez (score 1, 1 activación); contrato de proximidad conservado (resolución any/min por etiqueta, comparador estricto) y ambiguos reproducibles (conjunto ordenado por bits, aviso único). Verificado supervisor: play-window 36/36. Commit ae8b4d3. NOT_RUN: Play WASM en navegador real y ventana con display; el recurso del productor aún no se declara en la app WASM de preview (preview_runtime estaba siendo editado por otra sesión; el productor tolera la ausencia) — cablear cuando se libere; gates PipelineK.
<!-- SECTION:FINAL_SUMMARY:END -->
