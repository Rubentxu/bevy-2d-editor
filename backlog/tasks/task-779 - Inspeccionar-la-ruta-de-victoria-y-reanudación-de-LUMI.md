---
id: TASK-779
title: Inspeccionar la ruta de victoria y reanudación de LUMI
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:01Z'
updated_date: '2026-12-30T15:34:08Z'
labels:
  - estudios-2d
  - juego
  - agent-first
dependencies:
  - TASK-770
references:
  - crates/gameplay-runtime/src/campaign.rs
  - examples/lumi/campana/campana.json
priority: medium
ordinal: 779000
workflow_history:
  - at: '2026-12-29T10:46:02Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La campaña jugable y el mapa espacial resuelven relaciones distintas.

Reutilizar TASK-583, TASK-598, TASK-632, TASK-735. Punto de entrada en crates/gameplay-runtime/src/campaign.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Desde el nivel seleccionado en Mundo inspeccionar la condición de victoria y el destino efectivo de campaña. Identificar cuándo difieren el enlace espacial y la transición jugable.
- [ ] #2 Comparar en los ocho niveles el destino resuelto en Rust y el progreso leído por un agente, incluyendo reinicio del proceso y victoria final.
- [ ] #3 La derrota no desbloquea el siguiente nivel. Una referencia inválida lleva al origen del error sin borrar progreso. Separar el runner externo de la transición interna.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T05:26:15Z

---

Reserved by implementador for TASK-779 in isolated worktree /var/tmp/mcode-779 (branch mcode/task-779). Scope: Rust campaign victory routing + agent-read progress contrast over examples/lumi 8 levels; no push/close here.

---

created: 2026-12-30T05:51:57Z

---

Worker evidence (branch mcode/task-779, no push): domain inspection in gameplay-runtime campaign.rs (CampaignError typed with origin, LevelWinCondition from catalog parameters.pickup_count + match_state goal rule, CampaignCatalog::inspect_level with CampaignDestination/SpatialDivergence, parse_typed; String parse API preserved). Mundo glue inspect_campaign_level in editor-bevy world_validation.rs (first departing spatial link vs playable destination; serialized round-trip). Durable tests: campaign lib 12 passed (1 new), tests/campaign_inspection_779.rs 7 passed (both real 8-level catalogs, divergence matrix, defeat x4 outcomes x8 levels never unlocks, full chain Finished+AlreadyApplied, restarted-reader SaveStore reload incl. final win, invalid next typed with progreso.json byte-identical, committed TASK-569 v1 progreso.json reads back MigratedV1 8/8); gameplay-runtime full package green; editor-bevy world_validation 10 passed. Agent/process contrast (bld-built bins, shared target): play-window --campaign gravedad --headless -> 8 RESULT win + 7 CAMPAIGN_ADVANCE + CAMPAIGN_COMPLETE exit0; rerun new process source=primary complete from disk; broken catalog nivel-3->ghost-level exit3 naming origin, save sha256 unchanged 9a42263a; walk-right play-scene lose_enemy exit1 and campaign CAMPAIGN_DEFEAT progress-preserved 0/8 no advance. Limits NOT_RUN: browser/Mundo panel UI (inspection delivered as Rust service+CLI contrast per delegation; frontend presentation is follow-up), PipelineK quick/contracts receipts and task close (integration gate). Real-process restart covered by play-window reruns + SaveStore drop/reload tests; editor-scene-cli has no campaign read command (existing agent surfaces used: play-window/play-scene).

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 2c073f40bebf tree 4ec523f5d5e0; closed via scripts/backlog-close.mjs 2026-12-30. rebased 2 commits 3b6e40f+2c073f4 over origin/main 42d29f6 HEAD=2c073f40bebf9b8b8be8834e05a4f73d6a1e751b tree=360e6006 receiptTreeKey=4ec523f5d5e06e8507879eea059f67abfd1cba7c851cc9fcc5d94f3905734045 gates quick+contracts SUCCESS opensandbox-provider-tests NOT_RUN 0/16 no TASK189_TEST_OPENSANDBOX_URL focal campaign_inspection_779 7/7 gameplay-runtime lib86+pkg green editor-bevy world_validation 10/10 no conflicts
<!-- SECTION:FINAL_SUMMARY:END -->
