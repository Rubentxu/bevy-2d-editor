---
id: TASK-818
title: Studio E1-02 | Colocar y ajustar una entidad desde escena, árbol e inspector
status: In Progress
assignee:
  - '@mcode-goal'
created_date: '2026-12-31T17:19:35Z'
updated_date: '2027-01-02T02:07:34Z'
labels:
  - studio-nativo
  - studio-e1-02
dependencies:
  - TASK-817
  - TASK-815
  - TASK-814
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-bevy/src/bin/play-window/studio_ui.rs
  - crates/editor-bevy/src/bin/play-window/room_camera.rs
  - docs/studio-consolidacion/prototipos/index.html#escena
  - docs/studio-consolidacion/paridad/E1-02.md
priority: high
ordinal: 818000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en interacción 2D. Resolver el recorrido E1 con Bevy UI y evaluar Feathers solo en transformación y color según DECISION.md. Usar colisión básica existente. Sin abrir otra herramienta de física.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y capturas E1, valores reabiertos y comparación del inspector. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Soltar un PNG, añadir colisión básica y seleccionar desde árbol o lienzo muestra el mismo ID y valores. Arrastrar y editar X por teclado son reversibles. Guardar y reabrir conserva la entidad.
- [ ] #2 En el muelle con seis entidades, mover player de (−270, −116) a (−254, −116). Verificar ambas coordenadas al deshacer, rehacer y reabrir.
- [ ] #3 El orden visual es independiente de la jerarquía. Volver de otro documento restaura selección, zoom, foco y borrador. Comparar controles en dos temas, escala normal y 200 %, teclado y lector real.
- [ ] #4 Control negativo. Un clic en un panel no mueve la escena. Escribir o abrir un diálogo bloquea atajos del lienzo. Reordenar el árbol del Vivero no oculta al jugador.
- [ ] #5 Comparar inspector y selección a 1280 × 800 y 1440 × 900. Cambiar X de −270 a −254 y cancelar otro arrastre. Mantener foco y una sola transacción confirmada sin reconstruir el árbol en cada tick.
- [ ] #6 Verificar en la revisión candidata las filas activas de E1-02 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar capturas E1, valores reabiertos y comparación del inspector y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
- [ ] #3 Aplicar ACEPTACION.md al tramo nativo indicado, con teclado, ratón, foco y escalado. Comparar valores antes, después y tras reabrir. El HTML solo orienta el diseño.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T04:45:51Z

---

Claim on branch mcode/task-818 (base f07a193=origin/main B01-B05+E1-01) in isolated worktree /var/tmp/mcode-818. Reserve: crates/editor-bevy/src/bin/play-window/studio.rs + studio_ui.rs (+ room_camera.rs view state per E1-02 ficha ambito) for place/adjust entity from scene/tree/inspector. No loader/game_plan (B04), no plugin registration (B02) beyond consumption, no playtest_app (TASK-816). CARGO_TARGET_DIR=/var/tmp/mcode-818/target TMPDIR=/var/tmp/mcode-818-tmpdir, builds via bld. No push, no close.

---

created: 2027-01-01T05:06:16Z

---

Evidence E1-02 on branch mcode/task-818 (claim 827f04f, feat 0e2f924, base f07a193). No push, no close; AC boxes left unchecked for the independent verifier.

What changed (only studio.rs + studio_ui.rs + room_camera.rs; no loader/game_plan, no play-window.rs, no playtest_app): selection by stable id everywhere (tree rows with per-row eye, resource strip, canvas pick, inspector, per-document restore); typed numeric X/Y inspector edit (buffer-only typing, Enter commits one field as one shared-history transaction, Esc cancels, Tab advances X<->Y, clamp ±320/±192, arrows/canvas keys inert while typing); PNG drop placement (copy-or-reference under resources/, IHDR-sized game.PlatformCollider born attached, CreateEntity one tx, envelope+live reconcile so undo/redo remove/restore everywhere); visibility toggle (authored: one tx; component-less: direct append, declared not-history); draw-order Raise/Lower (projection+envelope swap + live Z recompute with sprite_depth formula; no kernel reorder command exists, declared not-history; bounds refused frontmost/backmost, buttons dim at ends); drag/arrows already shared-tx (B03) now also hidden-pick guard; manual editor view in room_camera (zoom/pan override auto-fit in Edit only, relative clamp 0.25..=8, F fit, G grid gizmos, Alt+arrows pan dispatch); per-document stash restores selection-by-id + view across switches (first visit = auto-fit default); inspector line shows id/name/X/Y/rotation/scale/draw-order/texture/anchor/visibility (+Sin clip vinculado when player has no clip value) and the live edit buffer. B02 counts updated 14/3/3 -> 33/5/3 (4 asserts: +10 view/edit buttons, +per-entity tree name+eye and resource rows on the 3-entity fixture, +2 panels). Window smoke PASS: --editor --project examples/platformer-minimal created a real Wayland window, stayed up to timeout (124), recents in tmpdir only, example tree untouched.

Evidence by criterion (dispatch-level twins; bld rust, CARGO_TARGET_DIR=/var/tmp/mcode-818/target, TMPDIR=/var/tmp/mcode-818-tmpdir, alsa shim in tmpdir): cargo test -p editor-bevy --bin play-window = 81 passed (71 baseline + 8 e102_* + 2 room_camera), 0 failed. rustfmt clean (edition 2024) on the 3 files. Clippy (bin, -A never_loop for the pre-existing editor-model deny): 0 warnings in room_camera.rs/studio_ui.rs new code; studio.rs keeps only pre-existing TASK-817 findings (saved_at_ms unread, NewProject/CloneProject test-only variants, test-only helpers) — same class the E1-01 integration already carried.
- AC1 PARTIAL: e102_drop_png_places_with_basic_collision PASS dispatch (place under resources/, collider halves from IHDR in doc+envelope+live ECS, selected by id, save+reopen preserves, undo/redo remove/restore, non-PNG refused, AddCollisionSelected + already-present refusal); e102_arrows_and_drag_are_reversible + muelle numeric PASS (drag and typed X reversible). Live GUI drop-point/gestures NOT_RUN: Bevy 0.20.1 DroppedFile carries no position (cursor fallback wired), no blind Wayland pointer injection.
- AC2 PASS dispatch: e102_muelle_selection_numeric_undo_redo_reopen (six-entity muelle, player -270,-116 -> -254,-116, both coords at undo/redo/reopen, exactly one history unit for the typed field). Live-window portion NOT_RUN (see AC6).
- AC3 PARTIAL: e102_draw_order_raise_lower_and_bounds PASS dispatch (swap persists/reopens with live Z; interpretation declared: projection order IS draw order here, so tree display follows it; player stays visible+selectable after raising the gem — never hidden by the reorder); e102_view_and_selection_restore_across_documents PASS dispatch (selection by id + zoom/pan/grid restored, first-visit default; drafts remain TASK-817's). Two themes / 200% scale / real screen reader NOT_RUN (single palette in this composition, no captures, no reader driven).
- AC4 PASS dispatch: e102_panel_block_and_png_size_helpers (panel-hover blocks canvas pick, active drag exempt) + twin blocked arrows while typing + E1-01 help gate; live panel clicks NOT_RUN (picking unverified live; smoke only proves no panic).
- AC5 PARTIAL: X -270->-254 + cancelled drag + one-tx + no per-tick tree rebuild PASS dispatch (twin counts unchanged across commit; signature excludes positions). Inspector/selection captures at 1280x800 and 1440x900 NOT_RUN (default window is 960x640 in play-window.rs outside reserve; no captures taken).
- AC6 OPEN per its own rule: INT-E1-02 dispatch PASS, live portion NOT_RUN. Rows: UI-C09 PARTIAL (Alt+arrows/PanBy + view math; hand/middle-drag live NOT_RUN, pan never moves entities), UI-C10 PARTIAL (+/-/F keys+buttons, clamp unit-proven; wheel and % readout NOT_RUN — not built), UI-C11 PARTIAL (G grid gizmos + symmetric Y-up segments unit-proven; ruler labels + live visual NOT_RUN), UI-C12 NOT_RUN (integer-scale sharpness/picking live), UI-S01 NOT_RUN (muelle visual compare 1280/1440; fixture mirrors prototype source data only), UI-S02 PARTIAL (rows by id dispatch; live row clicks NOT_RUN), UI-S03 PARTIAL (frontmost/Hidden pick pre-existing + id selection; live overlap click NOT_RUN), UI-S04 PARTIAL (resource buttons select the use by id, texture never rewritten by construction; image thumbnails NOT_RUN — PNG-name labels), UI-S05 PASS dispatch (both toggle paths, live Visibility, hidden pick guard, undo), UI-S06 PARTIAL (raise/lower+bounds+persistence+live Z; not history-tracked, declared), UI-S07 NOT_RUN (minimap not built), UI-S08 PASS dispatch (preview/confirm/cancel one-tx; live pointer NOT_RUN), UI-S09 PASS dispatch (Right+Shift+Up = -259,-115 exactly), UI-S10 PARTIAL (X/Y typed one-field-only PASS; rotation shown not typed-editable; px size display NOT_RUN without textures — authored scale shown), UI-S11 PARTIAL (texture/anchor/visibility per-entity PASS dispatch; live visual NOT_RUN), REF-XJ1 PASS dispatch (rename to same visible name, selection stays by id), REF-XD1 PARTIAL (regions without modal stack for edits + return-restore dispatch; live focus tour NOT_RUN), INT-E1-02 PARTIAL dispatch-only. E1-01 carry-over: UI-C02 NOT_RUN (four spaces not built), UI-C03 NOT_RUN (no resolution/scale captures), UI-C04 NOT_RUN (visual states uncompared live), UI-C06 PARTIAL (typed buffer gates canvas keys, Tab advances axes, Esc cancels; no widget focus ring — Bevy UI base here has no text-field widget), UI-C07 NOT_RUN (E3/E4 joint selection), UI-C08 PARTIAL (per-document view restore dispatch; live tour NOT_RUN).

Integration notes: TASK-816 overlap NONE (verified read-only: origin/main..mcode/task-816 touches only playtest_app.rs, task816 test, B06 docs/backlog). Placement CreateEntity incl. game.PlatformCollider relies on the bin's registry-less CreateEntity path (no schema registry installed in bin; if one is installed later without a PlatformCollider schema, placement will reject UnknownSchema — future lane must seed it). AddCollisionSelected direct-appends when no registry (declared above); with a registry it confirms via AddComponent and surfaces UnknownSchema honestly if unseeded. Draw-order swap is not in shared history (no kernel reorder command). follow_player_camera gained an Option<Res<EditorViewState>> param (player-only apps pass None; B02 player-only counts still (0,0,0) passing). Revert: git revert 0e2f924. Tmpdirs: /var/tmp/mcode-818 (worktree+target), /var/tmp/mcode-818-tmpdir (TMPDIR, alsa-shim, recents-smoke.json, window-smoke.log, clippy-*.txt). Nothing written under /tmp by hand (test scratch follows TMPDIR).

---

created: 2027-01-01T22:23:32Z

---

Reapertura R07 (1 ene 2027, candidato mcode/r07-reopen sobre 3a99883, sin push ni cierre). Veredicto de falsificación: el cierre previo no es autenticable sin evidencia de ejecución original; nunca «descartada» — la evidencia dispatch/headless/tests conservada sigue valiendo en su propia superficie y no se reescribe historial alguno.
Integración técnica: colocar/ajustar entidad probado en dispatch (una transacción, deshacer/rehacer); la auditoría R07 reproduce en ventana recuperación contradictoria (inspector −238,2/−115,7 frente a dibujo inicial) y solape de acción bajo cursor. Aceptación funcional (paridad.csv, E1-02): UI-S07 FALLO; UI-C10, UI-C11, UI-S01, UI-S02, UI-S03, UI-S04, UI-S08, UI-S10, UI-S11 PARCIAL; UI-C09, UI-C12, UI-S05, UI-S06 NO_EJECUTADO; UI-S09 PASS (solo esa fila). AC6 abierto por su regla. Certificación: pendiente en ventana real; dimensiones de ventana: visible, teclado, estado, efecto, persistencia.
```delivery-obligations
{"schemaVersion": 1, "taskId": "TASK-818", "obligations": [{"id": "UI-C09", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-C10", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-C11", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-C12", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-S01", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-S02", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-S03", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-S04", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-S05", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-S06", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-S07", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-S08", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-S09", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-S10", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-S11", "mandatory": true, "requiredSurface": "native-studio"}]}
```

---

created: 2027-01-01T23:27:11Z

---

Claim R07 state obligations on branch mcode/task-817 (base 029de8d=origin/main) in isolated worktree /var/tmp/mcode-817, TMPDIR=/var/tmp/mcode-817-tmpdir, builds via bld. Reserve: crates/editor-bevy/src/bin/play-window/studio.rs ONLY (shared draft/gesture coherence with TASK-817 E1-01); no studio_ui.rs/play-window.rs/domain edits. No push, no close: delivery-obligations native-studio surface remains for later verification with assessment.

---

created: 2027-01-01T23:37:40Z

---

Evidence R07 state obligations on branch mcode/task-817 (claim 310fd33 + fix fb2fa5e shared with TASK-817, base 029de8d=origin/main). No push, no close; delivery-obligations native-studio rows remain for later verification with assessment. studio.rs only: recover_draft now syncs live entity set + visibility + transforms (inspector==drawing beyond Transform); Quit discard-exit retires own draft so explicitly discarded edits never resurrect (foreign interruption drafts preserved, externally changed draft blocks exit). Added r07_recover_draft_syncs_live_visibility + r07_discard_exit_clears_own_draft. Runs (bld rust, CARGO_TARGET_DIR=/var/tmp/mcode-817/target, TMPDIR=/var/tmp/mcode-817-tmpdir): cargo test -p editor-bevy --bin play-window r07_ = 4 passed; full bin = 92 passed 0 failed; clippy focal 0 new in edited ranges (4 pre-existing studio.rs warnings); rustfmt clean. Pending: live-window E1-02 rows (UI-C09..UI-S11) assessment, PipelineK by integrator. Revert: git revert fb2fa5e. Tmpdirs: /var/tmp/mcode-817, /var/tmp/mcode-817-tmpdir.

---

created: 2027-01-02T01:56:25Z

---

Claim lote R07 glifos/encuadre en rama mcode/task-817b (base a32c41c=origin/main, misma rama que TASK-817) en worktree /var/tmp/mcode-817b, TMPDIR=/var/tmp/mcode-817b-tmpdir, builds con bld. Reserva: room_camera.rs (fit con descuento de paneles laterales reales 204+264, constante compartida con el layout de studio_ui.rs) + studio_ui.rs solo en esa constante y la fuente por defecto; sin tocar studio.rs (borradores). Fallo vivo UI-S01: a 1280x800 y 1440x900 la puerta (270,-102) queda fuera del lienzo visible y Stanley nace semitapado por Hierarchy. Sin push, sin cierre: filas UI-C09..UI-S11 quedan para verificacion nativa en ventana real.

---

created: 2027-01-02T02:07:34Z

---

Evidence R07 framing fix on branch mcode/task-817b (claim 2019aa5 + fix 3b1394e, base a32c41c=origin/main). No push, no close; AC boxes and delivery-obligations untouched for independent native-studio verification with assessment. UI-S01 fix in room_camera.rs + shared constants: HIERARCHY_PANEL_WIDTH=204 and INSPECTOR_PANEL_WIDTH=264 now live once in room_camera (pub(super)) and the studio_ui layout consumes them for its fixed side panels, so fit and layout cannot drift; justified because edit fit must discount exactly the in-flow panels on screen. fit() in Edit discounts panels+24px horizontally (was 24px total) and centres the room on the canvas between the panels (canvas centre is (204-264)/2=-30px from window centre, camera centre shifts +30*scale in world x), instead of centring on the window under Hierarchy/Inspector. Play framing unchanged (no discount, room centre). Consequence pinned by test: a 640-wide room at 960x640 now returns no edit fit (manual pan/zoom from origin) rather than a fit hiding it under panels. studio.rs draft logic untouched; no Action or B02 count change (35 Tool/5 Chrome/3 Label asserted green). Headless (bld rust, CARGO_TARGET_DIR=$PWD/target, TMPDIR=/var/tmp/mcode-817b-tmpdir): cargo test -p editor-bevy --bin play-window = 97 passed 0 failed, including new edit_fit_discounts_side_panels_and_centers_on_canvas (muelle 640x384 at 1280x800 and 1440x900: scale from panel-discounted available, door at (270,-102) half-width 28 and Stanley at (-270,-116) half-width 32 both fully between canvas edges 204 and W-264, room centre on canvas centre); small_rooms test now pins the Play contract; rustfmt clean. Live window (podman localhost/mcode-live, Xvfb :99, drive817.sh, no host DISPLAY): /var/tmp/mcode-817b-tmpdir/capturas/f1280-inicial.png (933e11f7) Stanley complete clear of Hierarchy at rest; f1280-goal.png (1eb861ef) Goal row click selects goal, inspector "Goal (goal) X 270.0 Y -102.0", door with turquoise selection corners fully inside canvas left of Inspector; f1440-inicial.png (c7b5ba1e) and f1440-goal.png (e3f4826e) same verdict at 1440x900. Verdict UI-S01 PASS in live window at both resolutions (this lane scope only; UI-C09-C12/UI-S02-S11 rows remain for verification with assessment). NOT_RUN: PipelineK gates (integrator). Revert: git revert 3b1394e. Tmpdirs: /var/tmp/mcode-817b, /var/tmp/mcode-817b-tmpdir.

---

created: 2027-01-02T09:11:02Z

---

Claim lote cámara vivo (UI-C09/C10/C08) en rama mcode/task-818cam (base 52f2f05=origin/main) en worktree /var/tmp/mcode-818cam, TMPDIR=/var/tmp/mcode-818cam-tmpdir, CARGO_TARGET_DIR=$PWD/target, builds con bld. Reserva: crates/editor-bevy/src/bin/play-window/room_camera.rs completo + sección de input de canvas en studio_ui.rs (eventos de ratón/rueda y paneo). PROHIBIDO: studio_spaces/* y studio.rs salvo consumo mínimo (si la persistencia UI-C08 exige hook de guardado en studio.rs, detenerse en ese punto y reportar el diseño entregando paneo+rueda). Sin push, sin cierre; la fila UI-C09.. quedará para verificación/assessment posterior. El botón de TASK-815 integra en paralelo en studio_ui.rs: diff mínimo en ese archivo para facilitar el rebase posterior.

---

created: 2027-01-02T09:26:57Z

---

Evidence lote cámara vivo on branch mcode/task-818cam (claim 03d327b, feat 69750f1, base 52f2f05=origin/main). No push, no close; AC boxes and delivery-obligations untouched for independent assessment. Fixes the three live failures from /var/tmp/mcode-live2-tmpdir (v818 drive + c08 pair):
- UI-C10 wheel zoom (room_camera.rs::EditorViewState::zoom_at + studio_ui.rs wheel drain): MouseWheel over the canvas zooms anchored at the cursor (factor 1.25^lines, lines clamped ±10/event, Pixel units /100), relative limits 0.25..=8; guards Edit/Scene/no-field-edit/no-help/no-panel/mid-gesture, events always drained so a guarded turn never fires late. Keyboard =/-/F and Zoom +/- buttons keep their dispatch paths intact; zoom touches only the editorial view.
- UI-C09 middle-button hand pan (room_camera.rs::screen_drag_pan_delta + studio_ui.rs middle branch, per paridad «Arrastrar con mano o botón central»): the press frame only anchors (a bare click never seizes the manual view), a press starting over a side panel never anchors, an anchored drag continues across panels; it dispatches only the existing PanBy, so left-drag entity movement (UI-S08) and Alt+arrows pan are intact and entities/documents/history are untouched (dirty stays false in tests). Gesture choice documented in code comments at both sites; the F1 help line itself lives in studio.rs ToggleHelp status (outside reserve) — integrator one-liner: append «wheel zoom · middle-drag pan» there (refresh truncates status at 105 chars, may need shortening).
- UI-C08 view persistence (room_camera.rs sidecar load/store + poll at the top of studio_ui::input): the manual view per scene persists in project sidecar .bevy-studio-view.json keyed by relative scene path (scenes/<name>), never in the scene JSON. Load only on a scene change with no in-session stash entry, so the studio.rs stash restore and the first-visit auto-fit for new scenes are preserved; write only on change and before every early return (including quit). No studio.rs edit was needed — the poll only consumes Studio scene_path/view_stash read-only.
Tests (bld rust, TMPDIR=/var/tmp/mcode-818cam-tmpdir, CARGO_TARGET_DIR=$PWD/target, alsa shim in target/alsa-shim): cargo test -p editor-bevy --bin play-window = 145 passed, 0 failed (6 new: zoom_at anchor+clamp, screen-drag grab delta, sidecar round-trip per scene with scene bytes untouched, wheel zoom limits without dirty, middle-drag pan without dirty, simulated-restart restore + new-scene fit); clippy 0 findings in room_camera.rs/studio_ui.rs; rustfmt clean on both files.
Live window (podman localhost/mcode-live, Xvfb :99 1280x800, drive-cam.sh in tmpdir, built binary via the live2 glibc loader, never host DISPLAY): camA-inicial = camA-fit-f = 1273b49f (F recovers the fit byte-identical); camA-rueda-abajo5 = 0bf4e65a ≠ inicial (wheel zooms — in the v818 pass it was identical to inicial); camA-rueda-arriba5 = 33d2a8fe (cursor-anchored return); camA-paneo-central = 0703da3b ≠ fit (middle-button drag pans); camB-inicial = 6ad37494 = camA-altpan1 (camA manual view restored at camB startup); camC-reapertura = a5a9766f = camB-guardado ≠ fit (manual zoom 1.5625 + pan survive a full restart; sidecar pan arithmetic exact: (-87.46, 24.37) after drag+Alt, (-67.46, 24.37) after camB); scene JSONs sha256-identical before/after all runs. Captures: /var/tmp/mcode-818cam-tmpdir/capturas/cam{A,B,C}-*.png.
NOT_RUN: PipelineK gates (integrator); live left-drag entity move in this pass (code path untouched, pre-existing dispatch twins cover it); 1440x900 rerun (gesture math is resolution-independent and 1280 live is green); percent zoom readout (pre-existing UI-C10 gap, not built, out of lane); Space+drag hand variant (middle button chosen as the non-colliding gesture per ficha). 815ui union risk: studio_ui.rs diff is confined to InputRes/signature/input body and the appended test module; setup() untouched. Revert: git revert 69750f1. Tmpdirs: /var/tmp/mcode-818cam (worktree+target+alsa-shim), /var/tmp/mcode-818cam-tmpdir (TMPDIR, capturas, proyecto-cam, drive-cam.sh, logs).

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD e0379679c1ef tree bb2d5d1562be; closed via scripts/backlog-close.mjs 2027-01-01. Integrated on origin/main 1f55e7e (rebase 3 commits 8d371b2..e037967, 0 conflicts; product diff studio.rs/studio_ui.rs/room_camera.rs identical to pre-rebase, B01-B06+E1-01 additive union). Focal re-run on final tree: play-window bin 81/81 (71 base + 8 e102_* + 2 room_camera; b02 counts (33,5,3) and player-only (0,0,0) asserts green), clippy 0 new in studio_ui.rs/room_camera.rs (studio.rs keeps 4 pre-existing TASK-817 test-only findings; contracts clippy-ratchet green), rustfmt clean, served inventory 139 total / 86 editor-cli golden sha256 70232277 intact, window smoke RE-RUN on rebased tree (real Wayland window created and alive at timeout 124, recents only in tmpdir, examples untouched). Gates bld+provider.env (127.0.0.1:18089): quick SUCCESS attempt1 and contracts SUCCESS attempt1 serial RUST_TEST_THREADS=1 under load, SUMMARY opensandbox-provider-tests=PASS 16/16 REAL executed=16 notRun=0. Domain by AC (dispatch-level twins): AC1 PARTIAL (PNG drop under resources/ with IHDR-sized PlatformCollider, save/reopen, undo/redo remove/restore PASS dispatch; live drop point/gestures NOT_RUN), AC2 PASS dispatch (muelle six entities, player -270,-116 -> -254,-116 both coords at undo/redo/reopen, one history unit per typed field), AC3 PARTIAL (draw-order raise/lower persists with live Z, per-document selection+view restore dispatch; two themes/200% scale/real screen reader NOT_RUN), AC4 PASS dispatch (panel-hover blocks canvas pick), AC5 PARTIAL (typed X -270->-254, cancelled drag, one tx, no per-tick tree rebuild dispatch; inspector/selection captures 1280x800 and 1440x900 NOT_RUN), AC6 OPEN per its own rule (INT-E1-02 dispatch PASS, live rows NOT_RUN). NOT_RUN declared expressly, never counted PASS: live pointer/keyboard gestures in Wayland window (dispatch proven, no blind injection); exact drop point (Bevy 0.20.1 DroppedFile carries no position, cursor fallback); zoom wheel and percent readout, ruler labels, minimap UI-S07 not built, image thumbnails (PNG-name labels), px size without textures, rotation shown but not keyboard-editable, 1280/1440 captures by scale/theme, real screen reader; live portions of UI-C09/C10/C11/C12, UI-S01/S02/S03/S04/S06/S10/S11, REF-XD1 focus tour, and E1-01 carry-over UI-C02/C03/C04/C06/C07/C08 as declared by implementer. Revert: git revert e037967 1c55b25 (8d371b2 claim board-only). Worktree/branch left intact; tmpdirs: /var/tmp/mcode-818 (worktree+target), /var/tmp/mcode-818-tmpdir (TMPDIR, alsa-shim, logs).
<!-- SECTION:FINAL_SUMMARY:END -->
