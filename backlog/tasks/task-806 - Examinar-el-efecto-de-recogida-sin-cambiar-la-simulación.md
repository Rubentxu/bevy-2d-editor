---
id: TASK-806
title: Examinar el efecto de recogida sin cambiar la simulación
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:09Z'
updated_date: '2026-12-30T20:07:50Z'
labels:
  - estudios-2d
  - efectos
  - agent-first
dependencies:
  - TASK-788
references:
  - crates/gameplay-runtime/src/collision.rs
  - frontend/src/components/RuntimePreviewInspector.tsx
priority: medium
ordinal: 806000
workflow_history:
  - at: '2026-12-29T10:46:09Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PickupBurst es un efecto de juego concreto. Es la prueba mínima para evaluar una futura herramienta de partículas.

Reutilizar TASK-569, TASK-655. Punto de entrada en crates/gameplay-runtime/src/collision.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Aislar una recogida en la repetición y observar origen, instante y desaparición del efecto. Identificar con claridad el alcance de esta visualización.
- [ ] #2 Comparar con la misma cinta y semilla la simulación con y sin presentación de las partículas. Coinciden puntuación, tick, estado y consumo del objeto.
- [ ] #3 Reiniciar limpia restos del efecto. Documentar lo que no se puede parametrizar sin inventar un sistema de emisores.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T07:20:40Z

---

Reserved on branch mcode/task-806 (worktree /var/tmp/mcode-806) from origin/main f8c3866. Building on TASK-788 tick/replay inspection; PickupBurst as minimal probe, no invented particle/emitter system.

---

created: 2026-12-30T07:31:28Z

---

Evidence on mcode/task-806 (HEAD e43a73a, from origin/main f8c3866): AC1 replay::observe_pickup_effects isolates pickup (tick 1, origin [0,0,0], fragments ticks 1-3, disappeared tick 4) with declared scope PICKUP_EFFECT_OBSERVATION_SCOPE; AC2 same tape+construction with/without PickupBurstEnabled: per-tick digests/snapshots/summaries identical, cross-verified both ways, score=1 consumed tick 1 both; AC3 restore_match_state/reset_match_state now despawn PickupBurst remnants (was 6 surviving, red-then-green). Focal: pickup_effect_replay 3/3; gameplay-runtime crate 151 passed/1 ignored (85 lib + integration). Clippy: no new warnings on touched lines (16 pre-existing elsewhere). NOT_RUN: editor-bevy player_presentation/task569_campaign (alsa-sys pkg-config absent in this env), Playwright (no new GUI surface), PipelineK gates (per delegation). Not parameterizable documented in collision.rs module docs; no emitter invented. Awaiting integration; task left In Progress.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 1a92af59e387 tree e0c9282d62e6; closed via scripts/backlog-close.mjs 2026-12-30. Integrado en origin/main dd669eb: rebasado a 1a92af59e38757516f2cc2890bd3b18367a73324 tree e0c9282d62e62c76a462d7403c882d61c6617eea6a45ddc7d43a85691ea2907a; quick+contracts PASS (bld); opensandbox-provider-tests NOT_RUN 16 tests (TASK189_TEST_OPENSANDBOX_URL not set), nunca PASS; focal re-ejecutada: pickup_effect_replay 3/3, gameplay-runtime 167 passed/1 ignored.
<!-- SECTION:FINAL_SUMMARY:END -->
