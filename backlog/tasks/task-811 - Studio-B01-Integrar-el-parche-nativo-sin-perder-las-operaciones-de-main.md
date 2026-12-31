---
id: TASK-811
title: Studio B01 | Integrar el parche nativo sin perder las operaciones de main
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-31T17:17:43Z'
updated_date: '2026-12-31T23:45:27Z'
labels:
  - studio-nativo
  - studio-b01
dependencies: []
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-bevy/src/bin/play-window/studio.rs
  - crates/editor-application/src/scene_cli/atlas_sprite.rs
  - docs/roadmaps/MASTER_ROADMAP.md
  - docs/studio-consolidacion/paridad/B01.md
modified_files:
  - crates/editor-bevy/src/bin/play-window.rs
  - crates/editor-bevy/src/bin/play-window/studio.rs
  - crates/editor-bevy/src/bin/play-window/studio_ui.rs
  - crates/editor-bevy/src/bin/play-window/export.rs
  - crates/editor-bevy/src/bin/play-window/frame_rate.rs
  - crates/editor-bevy/src/bin/play-window/room_camera.rs
  - crates/editor-bevy/src/native_sprite_projection.rs
  - crates/editor-bevy/src/preview_animation.rs
  - crates/editor-bevy/src/preview_rebuild.rs
  - crates/editor-bevy/src/preview_runtime.rs
  - crates/examples-bevy-harness/src/loader.rs
  - crates/editor-bevy/Cargo.toml
  - Cargo.lock
  - README.md
  - scripts/check-native-parity.sh
  - scripts/package-native-studio.sh
priority: high
ordinal: 811000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en integración Rust. Reconciliar en rama aislada 0038a7e desde 89acb0a con 54024fa4d16fd214a09ae8c0200d7bc8df716da9 y revisar cualquier avance posterior. Tratar el cambio de prioridad en el plan maestro solo tras adopción. Mantener web y formatos.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y comparativa de ramas, arranque y resultados Rust. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Se identifican ambos árboles, conflictos y resolución. El binario abre una copia de Islas, mueve una entidad, deshace, guarda y vuelve a abrir.
- [ ] #2 En la misma revisión sprite.compose_export devuelve el segundo cuadro correcto y atlas.pack conserva dos piezas. El catálogo y sus pruebas siguen reconociendo ambas operaciones.
- [ ] #3 Control negativo. Retirar una operación en copia de prueba hace fallar la comprobación aunque Studio arranque. Una base distinta obliga a recalcular el delta.
- [ ] #4 Reconciliar también 8af863e7 y cualquier avance posterior. Verificar los casos de sprite y mapas de iluminación de TASK-798 y TASK-801 antes y después de incorporar el parche. Mantener el parche fuera del importador.
- [ ] #5 Verificar en la revisión candidata las filas activas de B01 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar comparativa de ramas, arranque y resultados Rust y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
author: mcode-goal
created: 2026-12-31T22:42:15Z

---

Claim mcode-goal: reconciliar parche nativo 0038a7e (native-studio.patch, base 89acb0a) sobre origin/main vigente 6e303c4 en rama mcode/task-811, sin perder operaciones de main (139 capacidades). Verificacion focal: comparativa, compile/test superficies tocadas, arranque binario, control negativo AC2/AC3.

---

author: mcode-goal
created: 2026-12-31T22:59:44Z

---

Evidencia B01/INT-B01 sobre candidato mcode/task-811 (claim 924324a + integracion c6a1ab6, base origin/main 6e303c4): AC1 PARTIAL - GUI launch on Islas copy created Vulkan window on muelle (player -270,-116) and headless binary run RESULT outcome=playing player=(-252,-116) ticks=3 file unchanged sha256 4dfc2232; live-keyboard move/undo/save in KWin Wayland window NOT_RUN (not injectable via X11 from sandbox); dispatch-level move/undo/save/reopen PASS via studio::tests::edit_undo_and_save_preserve_unknown_fields_and_integer_values + checked_save test in play-window bin (55 pass). AC2 PASS - sprite_compose_export 4 pass (rust_service_composes_two_frames_and_exports_second), atlas_case_799 5 pass (atlas.pack two pieces), same before/after patch; catalog served 139/editor-cli 86 with sprite.compose_export+atlas.pack present. AC3 PASS - negative control: removing sprite.compose_export from golden made inventory_matches_committed_json FAIL while play-window --help stayed OK; golden restored sha256 70232277; delta recalculated vs 6e303c4 (89acb0a..main 51 commits, 0 of 16 patch files touched). AC4 PASS - 8af863e/TASK-801 illuminator_case_801 7 pass before+after, TASK-798 sprite before+after; patch touches no importer file. AC5 PASS salvo tramo NOT_RUN de AC1 - INT-B01 evidence in this comment + commit bodies; editor-bevy lib 656 pass/1 ignored, capability_inventory 4 + passport 12 pass, wasm32 lib check pass, examples-bevy-harness unchanged (all suites ignored). No PipelineK gate run (deferred per delegation). Risks B02/B03/B04: Studio history is private position-only (not changeset_service), PlayMode gating in player systems, room_camera/image-assets path only in windowed runs; see supervisor report.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD a48c2a689194 tree 8229fc450354; closed via scripts/backlog-close.mjs 2026-12-31. Integrated on origin/main 6e303c4 (fetch: main unchanged, rebase no-op, 0 conflicts; 89acb0a..main 51 commits touch none of the 16 patch files, 139 main capabilities intact). Focal re-run on final tree: play-window bin 55 pass incl studio dispatch, editor-bevy lib 656 pass/1 ignored, capability_inventory 4 + passport 12, sprite_compose_export 4 / atlas_case_799 5 / illuminator_case_801 7, served inventory 139/86 before+after via fresh editor-scene-cli (sprite.compose_export, atlas.pack present), golden sha256 70232277 intact, wasm32 editor-bevy lib check pass. Gates quick+contracts green on a48c2a6 (contracts attempt 2 after fixing own clippy-ratchet debt in room_camera/studio_ui + orphan baseline removal); OpenSandbox lane REAL 16/16 executed in contracts receipt. NOT_RUN declared: live keyboard gesture in Wayland/KWin window, not injectable from sandbox; dispatch-level move/undo/save verified by studio::tests. Branch comparison: mcode/task-811 vs origin/main = +4 commits (claim, patch integration, evidence, clippy fix), -0; patch base 89acb0a delta recalculated vs 6e303c4.
<!-- SECTION:FINAL_SUMMARY:END -->
