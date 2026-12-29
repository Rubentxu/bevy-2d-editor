---
id: TASK-765
title: Pasar un fotograma de Sprite a Atlas conservando su procedencia
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:57Z'
updated_date: '2026-12-29T15:19:21Z'
labels:
  - estudios-2d
  - atlas
  - agent-first
dependencies:
  - TASK-763
  - TASK-764
references:
  - frontend/src/components/SpriteStudioPanel.tsx
  - frontend/src/components/AtlasStudioPanel.tsx
  - crates/editor-application/src/scene_cli/atlas_sprite.rs
priority: high
ordinal: 765000
workflow_history:
  - at: '2026-12-29T10:45:57Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hoy se vuelven a introducir dimensiones a mano. Una fuente debe conservar el vínculo con sus píxeles y revisión.

Reutilizar TASK-221, TASK-222, TASK-385. Punto de entrada en frontend/src/components/SpriteStudioPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Desde un sprite con dos fotogramas enviar el segundo al atlas y volver al fotograma original. Un cambio posterior identifica la fuente desactualizada.
- [ ] #2 Repetir la selección por referencia y revisión en Rust y lote nativo. Comparar dimensiones y bytes decodificados del recorte resultante con el cuadro elegido.
- [ ] #3 Reintentar no duplica fuentes. Rechazar origen retirado o salida fuera del proyecto sin sobrescribir el último resultado válido. En web distinguir plan y escritura delegada.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T13:30:20Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 3; worktree aislado /var/tmp/mcode-765; no duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 1f14e0167318 tree 5f4e31d7652c; closed via scripts/backlog-close.mjs 2026-12-29. TASK-765 DONE: integ-765 rebased on origin/main cc21f57 and pushed ff to origin/main (now 1f14e01). Focal evidence at HEAD 1f14e01: cargo test editor-model atlas_packing sprite = 2 passed; editor-application sprite_cli scene_cli_sprite_to_atlas = 1 passed (crop dims/bytes, retry unchanged, stale revision_conflict exit4, removed origin exit3, outside-project exit5, last-valid preserved); playwright task765-sprite-to-atlas e2e = 3 passed (AC1 stale-after-later-change GUI, AC2 Rust+native parity dims/bytes, AC3 retry/removed/outside/delegated-write) with EDITOR_SCENE_CLI built from this HEAD. Gates: bld rust pipelinek run pipelines/ci/quick.pipeline.kts SUCCESS receipt head=1f14e01 tree=5f4e31d; contracts gate SUCCESS receipt head=1f14e01 tree=5f4e31d (opensandbox-provider-tests NOT_RUN 0/16 in receipt lane). Ajenos fixed root-cause to unblock contracts (red on origin/main since TASK-794): 3e333ab rig_parity field_reassign_with_default 2->0 + baseline entry removed (rig_parity tests 3 passed), 1f14e01 prettier format webmcp-catalog.ts. Feat commits 547a1f6 + dbba5b6 (+ inventory 83ca3e7) verified ancestors of origin/main.
<!-- SECTION:FINAL_SUMMARY:END -->
