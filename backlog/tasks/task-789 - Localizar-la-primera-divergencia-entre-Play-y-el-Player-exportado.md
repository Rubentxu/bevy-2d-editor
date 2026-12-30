---
id: TASK-789
title: Localizar la primera divergencia entre Play y el Player exportado
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:05Z'
updated_date: '2026-12-30T18:12:59Z'
labels:
  - estudios-2d
  - depuración
  - agent-first
dependencies:
  - TASK-788
references:
  - crates/editor-bevy/tests/replay_preview_differential.rs
  - crates/editor-bevy/tests/task559_lumi_cross.rs
  - frontend/src/components/RuntimePreviewInspector.tsx
priority: high
ordinal: 789000
workflow_history:
  - at: '2026-12-29T10:46:05Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Una comparación entre dos perfiles de prueba no cubre el ejecutable distribuido. Se necesita el mismo escenario bajo reloj controlado.

Reutilizar TASK-231, TASK-578, TASK-611, TASK-752. Punto de entrada en crates/editor-bevy/tests/replay_preview_differential.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito. Usar el reloj y paso de la cinta original, distinguir eventos de mensajes y observar el resultado de FixedUpdate sin duplicar sistemas de juego.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En Depuración sincronizar cinta, tick y estado. Una divergencia inyectada en la gravedad identifica el primer tick, actor, campo, valor esperado y observado.
- [ ] #2 En el mismo proyecto y semilla ejecutar Play, headless y binario exportado con entrada por tick y paso fijo declarado. Comparar posición, velocidad, colisión, gravedad, cámara, animación, eventos, estados, transiciones, recursos y orden observable de sistemas.
- [ ] #3 Igualdad exacta de eventos, conteos y estado discreto. Justificar por campo tolerancias float con precisión y unidades antes de la corrida. Un ejecutable ausente queda NOT_RUN.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
author: mcode-goal
created: 2026-12-30T06:33:34Z

---

Reserved by mcode-goal on branch mcode/task-789 (worktree /var/tmp/mcode-789) at f8c3866; building on TASK-788 tick-inspection/replay without duplicating systems.

---

author: mcode-goal
created: 2026-12-30T06:44:20Z

---

Implementation on mcode/task-789 (ca9ec52 domain comparator + declared tolerances, fd23799 capture/trace parser/triple-profile tests). Evidence: gameplay-runtime first_divergence 8/8 unit; editor-bevy first_divergence_profiles 4/4 (Play stepped vs headless equal incl. gravity/velocity/camera/events; injected gravity 1400->1540 localised tick 4 actor Player field gravity; exported play-window --headless --trace vs play-scene on lumi-derivado nivel-1 equal on trace fields); regressions queued_pause/second_enter (TASK-788), replay_preview_differential 3/3, play_window_headless 3/3. NOT_RUN declared: animation on jump fixture (neither leg publishes), velocity/gravity/camera/animation/events/inventory on exported trace surface, browser spec/tsc for the additive gravity readout (Rust JSON pinned), rich Lab event-order in profile legs (comparator unit level only; digest parity already in replay_preview_differential). Task left In Progress for integrator close.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD a2df0d1ce1d0 tree 1cb68957a79f; closed via scripts/backlog-close.mjs 2026-12-30. Integrator rebase onto origin/main 699010c clean additive (gameplay lib.rs campaign+first_divergence, preview_runtime anim_studio+capture_tick) plus fix(lint) a2df0d1 collapsible_if; focal re-run rebased tree: gameplay-runtime first_divergence 8/8, first_divergence_profiles 4/4, replay_preview_differential 3/3, play_window_headless 3/3, queued_pause+second_enter 2/2; gates quick PASS contracts PASS (clippy/eslint/prettier ratchets ok); opensandbox-provider-tests NOT_RUN 0/16 TASK189_TEST_OPENSANDBOX_URL unset declared notRun never PASS; task NOT_RUN limits in implementer comment stand.
<!-- SECTION:FINAL_SUMMARY:END -->
