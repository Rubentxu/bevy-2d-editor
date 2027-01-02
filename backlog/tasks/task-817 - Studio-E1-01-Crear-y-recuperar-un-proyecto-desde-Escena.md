---
id: TASK-817
title: Studio E1-01 | Crear y recuperar un proyecto desde Escena
status: In Progress
assignee:
  - '@mcode-goal'
created_date: '2026-12-31T17:19:17Z'
updated_date: '2027-01-02T02:07:33Z'
labels:
  - studio-nativo
  - studio-e1-01
dependencies:
  - TASK-812
  - TASK-813
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-bevy/src/bin/play-window/studio_ui.rs
  - crates/editor-bevy/src/bin/play-window/studio.rs
  - docs/studio-consolidacion/prototipos/index.html#escena
  - docs/studio-consolidacion/paridad/E1-01.md
priority: high
ordinal: 817000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en interfaz Bevy. Implementar el inicio nativo, recientes, copia de ejemplo y recuperación de borradores. No ejecutar código del proyecto al abrirlo.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y grabación de primera apertura y prueba de recuperación. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Sin terminal, crear una sala vacía en una ruta nueva, guardarla, cerrar y abrir desde recientes. Clonar un ejemplo conserva el original intacto.
- [ ] #2 Con cambios pendientes, cambiar de proyecto permite guardar, descartar o cancelar. Tras interrupción se puede comparar y recuperar el borrador sin sustituir el último guardado.
- [ ] #3 Control negativo. Una ruta reciente inexistente o un project.json inválido ofrece localizar o volver. Cancelar no pierde el documento activo ni cambia su revisión.
- [ ] #4 Abrir la misma sala por dos rutas de usuario, incluida una con caracteres acentuados. Cancelar salida con trabajo pendiente, comprobar el borrador y restaurar el foco de edición.
- [ ] #5 Verificar en la revisión candidata las filas activas de E1-01 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar grabación de primera apertura y prueba de recuperación y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
- [ ] #3 Aplicar ACEPTACION.md al tramo nativo indicado, con teclado, ratón, foco y escalado. Comparar valores antes, después y tras reabrir. El HTML solo orienta el diseño.
<!-- DOD:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Reapertura por regresión de AC2 sobre 3a99883. La recuperación leía el desplazamiento del jugador pero el lienzo seguía mostrando la posición anterior. El piloto 10 sincroniza las transformaciones y comprueba la revisión del borrador antes de escribir o descartar. Ensayo previo en Islas de Bronce con X11 virtual a 1280×800 y escala 1. Guardar llevó X de −270 a −260. La evidencia histórica de despacho se conserva. Pendientes la aceptación en ventana, la matriz E1-01 y los recibos del candidato.
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T02:12:48Z

---

Claim on branch mcode/task-817 (base 34ef0c9=origin/main B01+B02+B03) in isolated worktree /var/tmp/mcode-817. Reserve: crates/editor-bevy/src/bin/play-window/studio.rs + studio_ui.rs (Studio project/scene session: create/clone/recents/draft recovery/pending switch). No loader/game_plan (B04 reserve), no push, no close.

---

created: 2027-01-01T02:36:48Z

---

Evidence E1-01 on branch mcode/task-817 (claim 2dcb400+0e15334, feat 4c4c87e, base 34ef0c9). No push, no close; AC boxes left unchecked for the independent verifier.

What changed (only crates/editor-bevy/src/bin/play-window/studio.rs + studio_ui.rs; no loader/game_plan, no play-window.rs): project session in Studio — create_project (new project.json + empty room, refuses overwrite), clone_project (tree copy skipping target/.git, refuses non-empty dst, original byte-identical), MRU recents (cap 8, persisted via BEVY_STUDIO_RECENTS_FILE or XDG, recorded on open/switch), interruption drafts (autosaved beside the scene as <scene>.draft.json on every confirmed edit/undo/redo/drag preview; detected at open when base_revision==saved revision; compare via draft_diffs; recover fills working copy only; save clears it), pending project change (dirty opens arm save/discard/cancel F2/F3/F4 instead of the old flat refusal; Reload keeps refuse-if-dirty), locate-or-go-back negatives, contextual-help gate (F1; canvas keys inert while open, UI-C05), empty-room guards, Recent/Recover draft/Discard draft/Help buttons. Opening any project is data-only: JSON parsed, never compiled/executed.

Evidence by criterion (dispatch-level headless twins; bld rust, CARGO_TARGET_DIR=\/var/tmp/mcode-817/target, TMPDIR=/var/tmp/mcode-817-tmpdir, alsa shim generated):
- AC1 PARTIAL: e101_create_empty_room_save_close_reopen_from_recents PASS (new path with spaces, empty room safe, save, check_recent reopen same revision+values; overwrite refused); e101_clone_example_preserves_original PASS (tree digest equal, edit copy, original bytes/position intact). Live GUI path entry NOT_RUN: Bevy UI base has no file dialog here, so New/Clone carry explicit paths at dispatch; Recent button + drag-drop Open work live. Window smoke PASS: --editor --project examples/platformer-minimal created a real Wayland window and stayed up until timeout (exit 124), recents recorded, example tree untouched.
- AC2 PASS (dispatch): e101_pending_switch_offers_save_discard_cancel (cancel intact, save&switch persists outgoing, discard&switch loses only the edit + draft removed); e101_draft_recovery_after_interruption (draft autosaved, saved bytes stay at rev1, diffs show floor (3,3)->(3,4), recover dirty with baseline rev1, save publishes+clears, discard drops draft only).
- AC3 PASS (dispatch): e101_negative_recent_missing_or_invalid_keeps_active (missing path, garbage project.json, sceneless project.json, poisoned recents: all answer locate it or go back with json/revision/selection/dirty unchanged; edit continues after); e101_switch_save_to_corrupt_scene_fails_cleanly.
- AC4 PASS (dispatch): e101_same_room_two_routes_accented_cancel_restores_focus (dir route == scene route == recents route incl. 'sala áéí ñandú', same revision/logical path; Quit arms ask changing nothing, draft on disk, SwitchCancel restores selected=gem and editing works).
- AC5 OPEN per its own rule: INT-E1-01 dispatch PASS but live-window portion NOT_RUN. UI-C01 PARTIAL (title already names project/scene + dirty marker; single-tool orientation moot). UI-C02 NOT_RUN (four spaces/tabs 1-4 not built; E2/E3/E4 scope). UI-C03 NOT_RUN (no side panels, no 1280/1440/125% captures). UI-C04 NOT_RUN (visual states uncompared live). UI-C05 PARTIAL (e101_help_blocks_canvas_shortcuts PASS dispatch+key-message: F5/arrows inert under help, positive control after close; help is status text, no dialog widget). UI-C06 NOT_RUN (no authoring text fields exist; Tab still selects next entity). UI-C07 NOT_RUN (joint clip/bone selection absent, E3/E4). UI-C08 NOT_RUN (no per-document camera framing state yet).

Runs: cargo test -p editor-bevy --bin play-window = 71 passed (63 baseline + 8 new e101_*), 0 failed. Clippy focal: 0 warnings in studio.rs/studio_ui.rs. rustfmt clean on both files. Integration notes: B02 tool counts updated 10->14 (4 asserts, new buttons); B03 stale-writer file inventory now excludes the .draft.json sidecar (its scene/derived claims unchanged, asserted in-code); B04 files untouched (create writes minimal project.json; game_plan classification of empty projects remains B04 lane). Recents store paths as given (relative CLI paths stay relative). NOT_RUN express: live Wayland keyboard/pointer/keys, first-open recording, file-dialog path entry, scale/resolution captures. Revert: git revert 4c4c87e. Tmpdirs: /var/tmp/mcode-817 (worktree+target), /var/tmp/mcode-817-tmpdir (TMPDIR, recents-test.json, window-smoke.log).

---

created: 2027-01-01T22:23:23Z

---

Reapertura R07 (1 ene 2027, candidato mcode/r07-reopen sobre 3a99883, sin push ni cierre). Veredicto de falsificación: el cierre previo no es autenticable sin evidencia de ejecución original; nunca «descartada» — la evidencia dispatch/headless/tests conservada sigue valiendo en su propia superficie y no se reescribe historial alguno.
Integración técnica: crear/recuperar proyecto probado en dispatch/headless más salida normal/reapertura de ficheros; no acredita gestos de ventana. Aceptación funcional (paridad.csv, E1-01): UI-C01 PARCIAL, UI-C02 FALLO, UI-C03 FALLO, UI-C04 PARCIAL, UI-C05 PARCIAL, UI-C06 BLOQUEADO, UI-C07 BLOQUEADO, UI-C08 BLOQUEADO; AC5 abierto por su regla. Incluye la incidencia de borrador recuperado con inspector ≠ dibujo y borrador de edición deshecha ofrecido al reabrir (LEEME R07). Certificación: pendiente en ventana real; dimensiones de ventana: visible, teclado, estado, efecto, persistencia.
```delivery-obligations
{"schemaVersion": 1, "taskId": "TASK-817", "obligations": [{"id": "UI-C01", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-C02", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-C03", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-C04", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-C05", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-C06", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-C07", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-C08", "mandatory": true, "requiredSurface": "native-studio"}]}
```

---

created: 2027-01-01T23:27:05Z

---

Claim R07 coherence fix on branch mcode/task-817 (base 029de8d=origin/main; PR #309 already landed recover-sync, preview-no-autosave and undo-clears-own-draft) in isolated worktree /var/tmp/mcode-817, TMPDIR=/var/tmp/mcode-817-tmpdir, builds via bld. Reserve: crates/editor-bevy/src/bin/play-window/studio.rs ONLY (draft recovery/cancel/autosave coherence). Forbidden: studio_ui.rs, play-window.rs, editor-application domain, other task cards. No push, no close: native-studio acceptance remains for later verification with assessment.

---

created: 2027-01-01T23:37:36Z

---

Evidence R07 draft coherence on branch mcode/task-817 (claim 310fd33 + fix fb2fa5e, base 029de8d=origin/main). No push, no close; AC boxes unchecked for independent native-studio verification with assessment. Base note: origin/main advanced 0bc026d->029de8d (PR #309) before worktree creation, so defects 1-3 mechanisms were already fixed there (recover syncs Transform, drag preview no longer autosaves, undo-to-saved clears own draft; r07_ 2 passed at base, no #[ignore] present to remove). Residual fixed in studio.rs only: (a) Quit discard-exit now clear_owned_draft before AppExit (checked remove; foreign pending draft preserved; external change blocks exit staying open) closing gesto B clean-close resurrection; (b) recover_draft also sync_live_entities + visibility sync before transforms. Tests added: r07_discard_exit_clears_own_draft (own cleared, foreign survives clean close, blocked negative), r07_recover_draft_syncs_live_visibility. TDD red before fix: discarded draft must not resurrect; live Visibility Inherited != Hidden. Runs (bld rust, CARGO_TARGET_DIR=/var/tmp/mcode-817/target, TMPDIR=/var/tmp/mcode-817-tmpdir, alsa shim via tools/alsa-shim.sh): cargo test -p editor-bevy --bin play-window r07_ = 4 passed 0 failed (no --ignored); full bin = 92 passed 0 failed 0 ignored. Clippy focal (-A clippy::never_loop for pre-existing editor-model deny): 4 pre-existing studio.rs warnings (98 saved_at_ms, 312 envelope_position, 560 variants, 826 entity/draft_diffs), 0 in edited ranges; log /var/tmp/mcode-817-tmpdir/clippy-focal.txt. rustfmt --edition 2024 --check studio.rs clean. Pending for acceptance: live native-window gesture/reopen assessment (Recover draft button surface in studio_ui.rs untouched by reserve), PipelineK gates by integrator. Revert: git revert fb2fa5e (310fd33 board-only). Tmpdirs: /var/tmp/mcode-817 (worktree+target), /var/tmp/mcode-817-tmpdir.

---

created: 2027-01-02T01:56:20Z

---

Claim lote R07 glifos/encuadre en rama mcode/task-817b (base a32c41c=origin/main) en worktree /var/tmp/mcode-817b, TMPDIR=/var/tmp/mcode-817b-tmpdir, builds con bld. Reserva: studio_ui.rs (fuente por defecto del Studio con glifos completos) + room_camera.rs (fit) + assets/fonts empaquetados; sin tocar studio.rs (borradores) salvo constante compartida justificada si hiciera falta. Fallos vivos: UI-C04 (Animacion/Rot con cuadros por fuente por defecto sin o-grado) y UI-S01 (puerta fuera del lienzo y Stanley semitapado a 1280x800/1440x900). Sin push, sin cierre: AC y delivery-obligations quedan para verificacion nativa en ventana real.

---

created: 2027-01-02T02:07:33Z

---

Evidence R07 glyph fix on branch mcode/task-817b (claim 2019aa5 + fix 3b1394e, base a32c41c=origin/main). No push, no close; AC boxes and delivery-obligations untouched for independent native-studio verification with assessment. UI-C04 fix in studio_ui.rs only (studio.rs untouched): setup now installs the vendored DejaVu Sans (crates/editor-bevy/assets/fonts/DejaVuSans.ttf, 759720 bytes, sha256 ae7b7855e115a5966d8b1b3f80f254ccc117ec86f9965e202ee2940453837280, unmodified from Ubuntu noble fonts-dejavu-core in the localhost/mcode-live image, LICENSE-DejaVu.txt alongside) at the default font handle via Option<ResMut<Assets<Font>>>, replacing Bevy embedded FiraMono-subset (ASCII-only; verified by cmap parse: it maps o-acute/U+00F3, degree/U+00B0, times/U+00D7, middle-dot/U+00B7, em-dash/U+2014, arrow/U+2192, plus-minus/U+00B1, i-acute/U+00ED all to .notdef, DejaVu maps every one, and every char of the current window samples). Headless (bld rust, CARGO_TARGET_DIR=$PWD/target, TMPDIR=/var/tmp/mcode-817b-tmpdir): cargo test -p editor-bevy --bin play-window = 97 passed 0 failed (94 baseline + embedded_default_font_covers_current_window_glyphs + setup_installs_vendored_font_at_default_handle + room_camera edit-fit test; B02 counts 35 Tool/5 Chrome/3 Label still asserted green by the existing suite); rustfmt --edition 2024 clean on studio_ui.rs/room_camera.rs; bin build back to the 4 pre-existing studio.rs warnings, 0 in edited files. Live window (podman localhost/mcode-live, Xvfb :99, drive817.sh in tmpdir, no host DISPLAY): /var/tmp/mcode-817b-tmpdir/capturas/f1280-inicial.png (933e11f7) and f1440-inicial.png (c7b5ba1e) show tab "3 Animacion" with o-acute and inspector "Rot 0° Scale 0.63×0.63 · Center · Visible · Sin clip vinculado" with no box glyph anywhere; f1280-anim.png/f1440-anim.png show the Animation shell title likewise. Verdict UI-C04 PASS in live window at 1280x800 and 1440x900 (this lane scope only; UI-C01/C02/C03/C05-C08 rows remain for verification with assessment). NOT_RUN: PipelineK gates (integrator). Same commit also carries the TASK-818 UI-S01 camera fit. Revert: git revert 3b1394e. Tmpdirs: /var/tmp/mcode-817b (worktree+target), /var/tmp/mcode-817b-tmpdir (captures, project copies, glibc copy, logs).

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 30dcab9dec3e tree 96b34b9f8b7f; closed via scripts/backlog-close.mjs 2027-01-01. Integrated on origin/main 31383b4 (rebase 4 commits 3133401..5522f9f, 0 textual conflicts; +1 own-debt fix 30dcab9). Additive union verified: B02 tool counts 10->14 (4 asserts, new Recent/Recover/Discard/Help buttons), B03 stale-writer file inventory excludes .draft.json sidecar (scene/derived claims unchanged), B04 loader/game_plan and B05 reimport/catalog files untouched by the diff (only studio.rs+studio_ui.rs+backlog). Focal re-run on joined tree: play-window bin 71/71 (63 base + 8 e101_*), 0 failed; clippy 0 findings in studio.rs/studio_ui.rs (sole deny error pre-existing editor-model atlas.rs:1745 never_loop, untouched; contracts clippy-ratchet green); rustfmt clean (edition 2024); served inventory 139 total / 86 editor-cli via fresh editor-scene-cli, sha256 70232277 intact, sprite.compose_export+atlas.pack present. Gates bld+provider.env (127.0.0.1:18089): quick SUCCESS attempt2 (attempt1 on 5522f9f superseded by globals fix) and contracts SUCCESS attempt2 serial RUST_TEST_THREADS=1 (attempt1 FAIL globals-inventory: undeclared static NULL studio.rs:552, fixed by declaring it in globals-inventory.yaml with owner TASK-817, stale stamps retired, full re-run; attempt2 SUMMARY opensandbox-provider-tests=PASS 16/16 REAL executed). Domain by AC (dispatch-level headless twins): AC1 PARTIAL create/clone/recents PASS at dispatch, live GUI path entry NOT_RUN; AC2 PASS pending switch save/discard/cancel + draft autosave/compare/recover without replacing saved; AC3 PASS missing/invalid recent or project.json answers locate-or-go-back with active doc/revision/selection untouched; AC4 PASS same room via dir/scene/recents routes incl accented path, cancel-exit keeps draft and restores editing focus. NOT_RUN declared expressly, never PASS: live Wayland window path entry and gesture (Bevy UI base has no file dialog here; dispatch is what was proven, no blind keyboard injection); UI-C02/C03/C04/C06/C07/C08 NOT_RUN out of E1-01 scope (four spaces/side panels/visual states/authoring fields/joint clip-bone selection/per-document framing not built, E2/E3/E4 lanes); UI-C01/UI-C05 PARTIAL as implementer declared; AC5 stays OPEN for its live-window portion per its own rule (mandatory row not executed live), INT-E1-01 dispatch PASS only. Revert: git revert 30dcab9 5522f9f a554cdc (claims board-only). Worktree/branch left intact; tmpdirs: /var/tmp/mcode-817 (worktree+target), /var/tmp/mcode-817-tmpdir (TMPDIR, provider.env, caps-fresh.json, clippy-focal.txt, contracts-attempt2.log).
<!-- SECTION:FINAL_SUMMARY:END -->
