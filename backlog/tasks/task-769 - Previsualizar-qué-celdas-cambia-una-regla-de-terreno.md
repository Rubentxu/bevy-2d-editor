---
id: TASK-769
title: Previsualizar qué celdas cambia una regla de terreno
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:58Z'
updated_date: '2026-12-30T22:18:07Z'
labels:
  - estudios-2d
  - mapa
  - agent-first
dependencies:
  - TASK-768
references:
  - frontend/src/components/AutoLayerPanel.tsx
  - frontend/src/components/TilesetPanel.tsx
  - crates/editor-model/src/world_studio.rs
priority: medium
ordinal: 769000
workflow_history:
  - at: '2026-12-29T10:45:58Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La intención pintada en IntGrid y la salida automática requieren vistas distinguibles.

Reutilizar TASK-96, TASK-225, TASK-564. Punto de entrada en frontend/src/components/AutoLayerPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Alternar entrada y resultado en el mismo encuadre. Una regla 3 × 3 destaca solo las celdas afectadas y permite cancelar antes de aplicar.
- [ ] #2 Una misma entrada y regla por Rust y GUI generan idénticas celdas. Repetir no acumula objetos ni modifica la capa manual.
- [ ] #3 Verificar bordes y conflicto de revisión. Deshacer restaura la regla anterior y su resultado tras reabrir.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T08:07:46Z

---

Reserva mcode-goal: worktree /var/tmp/mcode-769 rama mcode/task-769 desde origin/main; implementacion focal Rust+GUI preview terreno.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 2c3505606787 tree f5540162867b; closed via scripts/backlog-close.mjs 2026-12-30. TASK-769 integrated on rebased tree over origin/main 782b3f7 (6 commits to 2c3505606787957453210c941e3e3affceb9eeab incl prettier fix); focal re-executed: editor-bevy auto_layer_preview 4/4 + auto_layer_roundtrip 9/9, editor-model auto_layer 10/10 + asset_operation_log 37/37, playwright task769 3/3, domain auto-layer 6/6; inventory re-measured specs 310/310 rust 261 configs 117/101 full-union 219; gates bld quick+contracts SUCCESS receipts quick/contracts head=2c35056 tree=f5540162867bc80ec5a11050537d751e92c0499a77350646132a12a15f6ac235; opensandbox-provider-tests NOT_RUN 0/16 executed (no TASK189_TEST_OPENSANDBOX_URL), never counted PASS
<!-- SECTION:FINAL_SUMMARY:END -->
