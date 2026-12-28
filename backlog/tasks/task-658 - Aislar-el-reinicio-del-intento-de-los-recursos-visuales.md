---
id: TASK-658
title: Aislar el reinicio del intento de los recursos visuales
status: Done
assignee: []
created_date: '2026-12-28T09:37:23Z'
updated_date: '2026-12-28T11:12:12Z'
labels:
  - preview
  - r24
  - r24-08c
dependencies: []
priority: medium
ordinal: 658000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-08c · clear_attempt_inputs coordina reloj, flancos del salto, teclado y acumulador en el módulo de presentación.
Agrupar el ciclo de intento de Preview en un módulo interno de sesión. Mantener el orden de entrada y salida de Bevy y los contratos WASM.
Antecedentes TASK-626
Base 1245cc5 · crates/editor-bevy/src/preview_runtime.rs:2841
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Tras soltar y reiniciar, reloj y resto vuelven a cero y el jugador responde al siguiente salto real.
- [x] #2 Un salto pendiente no atraviesa el reinicio y salir de Play conserva el documento editado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Ciclo de intento extraído a preview_attempt_session.rs (clear_attempt_inputs, gates, MatchResetRequested) sin cambio de comportamiento; orden de sistemas y contratos WASM intactos (build WASM NOT_RUN declarado). Evidencia: cargo test -p editor-bevy --lib preview -> 79 passed (supervisor reverificado). Commit 3dacf72.
<!-- SECTION:FINAL_SUMMARY:END -->
