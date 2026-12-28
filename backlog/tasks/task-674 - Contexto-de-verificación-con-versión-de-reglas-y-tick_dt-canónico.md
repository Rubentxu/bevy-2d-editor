---
id: TASK-674
title: Contexto de verificación con versión de reglas y tick_dt canónico
status: Done
assignee: []
created_date: '2026-12-28T12:40:09Z'
updated_date: '2026-12-28T13:32:11Z'
labels:
  - r25
  - r25-04
  - runtime-verificacion
dependencies: []
priority: medium
ordinal: 674000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-04 · crates/editor-bevy/src/runtime_service.rs:1793,1857,1905 anuncia tick_dt_secs en la vinculación; crates/examples-bevy-harness/src/observability.rs:616 no recibe el reloj vigente. Introducir un contexto de verificación con versión de reglas y duración canónica.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Contexto de verificación con versión de reglas y duración canónica contrastado contra el runner, y contador contrastado con su historial.
- [x] #2 Dos recibos con idénticas entradas y distinta cadencia no son intercambiables; se prueba también el histórico a 10 Hz.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
ReceiptVerificationContext (versión de reglas + duración canónica derivada) en observability.rs; runtime contrasta tick contra el runner y contadores contra el historial antes de verify_bound, publicando simulation_rules_version y el veredicto del contexto. Evidencia: runtime_inspect627 -> 28 passed reverificado (cadencias cruzadas no intercambiables, histórico 10 Hz, contadores falsificados). NOT_RUN: suite causal_observability (8 #[ignore] upstream). Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
