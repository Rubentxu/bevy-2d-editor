---
id: TASK-774
title: Editar relieve y normales en una vista iluminada del sprite
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:00Z'
updated_date: '2026-12-30T23:50:40Z'
labels:
  - estudios-2d
  - materiales
  - agent-first
dependencies:
  - TASK-758
references:
  - crates/editor-model/src/sprite_illuminator.rs
  - crates/editor-bevy/src/sprite_illuminator.rs
  - crates/editor-application/src/scene_cli/atlas_sprite.rs
priority: medium
ordinal: 774000
workflow_history:
  - at: '2026-12-29T10:46:00Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El modelo y la ruta nativa existen. Falta comparar la respuesta visual sobre el mismo recurso.

Reutilizar TASK-224. Punto de entrada en crates/editor-model/src/sprite_illuminator.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En Iluminación a ventana completa alternar color, relieve, normales y emisión. Mover la luz sobre dos pendientes invierte el lado iluminado sin ensuciar el documento.
- [ ] #2 Misma entrada y parámetros en el servicio y en illuminator-pack-set generan mapas equivalentes por píxel. Documentar la orientación del eje vertical.
- [ ] #3 Editar, cancelar y volver a abrir. Verificar que cambiar la luz de prueba no modifica el hash y que un destino sin material informa el límite.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
author: mcode-goal
created: 2026-12-30T08:49:33Z

---

Claim: mcode-goal on mcode/task-774 (/var/tmp/mcode-774) from origin/main. Implementing AC1-3 reusing TASK-224 illuminator; no push.

---

author: mcode-goal
created: 2026-12-30T09:13:11Z

---

Implementation evidence (branch mcode/task-774, not pushed): AC1 full-window Iluminación studio toggles color/relief/normals/emission and test light inverts lit side without moving sprite revision (Playwright task774 AC1 PASS). AC2 shared generate_illuminated_maps service == illuminator-pack-set per pixel incl. Y-down/OpenGL note (Rust sprite_illuminator_cli task774 test PASS; editor-scene-cli binary run PASS, sheet mid G=157). AC3 draft relief edit -> guarded leave cancel keeps edit -> discard/reopen restores document, revision unchanged; destination without material returns typed destination_without_material (Playwright AC3 PASS). Declared NOT_RUN: emissive painting in GUI (black generated map shown), illuminated material attach in scene preview. Rust focal: editor-model task774 4 passed; editor-application sprite_illuminator_cli 5 passed; editor-bevy check PASS; tsc PASS; node-proofs quick PASS (panel-composition 32 assertions).

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD b44d9c25b1d3 tree 2a6add4799f0; closed via scripts/backlog-close.mjs 2026-12-30. Integrated onto origin/main 899f171 (clean rebase + fixes f5f51f8 inventory union 219->220 budgets measured specs311/configs118, 4cbd863 clippy debt fixed in code baseline untouched, b44d9c2 eslint debt fixed + orphan entry removed shrink-only). Focal re-executed on rebased tree: editor-model task774 4 passed; editor-application sprite_illuminator_cli 5 passed; editor-bevy check PASS; tsc PASS; Playwright task774 AC1+AC3 2 passed. Gates via bld CARGO_TARGET_DIR=target: quick SUCCESS, contracts SUCCESS; opensandbox-provider-tests NOT_RUN 0/16 (TASK189_TEST_OPENSANDBOX_URL unset) declared never PASS. Implementation-declared limits remain NOT_RUN: emissive painting in GUI, illuminated material attach in scene preview.
<!-- SECTION:FINAL_SUMMARY:END -->
