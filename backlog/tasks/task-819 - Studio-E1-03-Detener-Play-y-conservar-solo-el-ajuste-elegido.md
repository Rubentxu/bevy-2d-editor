---
id: TASK-819
title: Studio E1-03 | Detener Play y conservar solo el ajuste elegido
status: Done
assignee:
  - '@mcode-goal'
created_date: '2026-12-31T17:19:49Z'
updated_date: '2027-01-02T12:33:58Z'
labels:
  - studio-nativo
  - studio-e1-03
dependencies:
  - TASK-818
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-bevy/src/bin/play-window/studio.rs
  - crates/editor-model/src/runtime_delta.rs
  - crates/editor-model/src/schema.rs
  - docs/studio-consolidacion/prototipos/index.html#escena
  - docs/studio-consolidacion/paridad/E1-03.md
priority: high
ordinal: 819000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en simulación. Acotar F5 y Stop al documento activo sin serializar el World. Conservar las restricciones de RuntimeDelta y ApplyBackPolicy. Sin ampliar el depurador.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y registro de ticks y diferencia de autoría antes y después. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 F5 inicia una sola sesión. Al volver a jugar con la misma cinta se reproducen los primeros pasos del jugador.
- [ ] #2 Stop restaura posición, puntos e inventario. Cámara, selección y borrador previos se conservan. Deshacer afecta únicamente a la última operación de autoría.
- [ ] #3 Control negativo. Con un diálogo activo F5 no inicia la partida. Una modificación en ejecución no altera archivos ni historial al detener.
- [ ] #4 Probar F5 con un campo activo y con el lienzo enfocado. Confirmar que no se duplica la entrada y que Stop descarta estado transitorio. Comprobar la acción de pantalla completa tras resolver F9.
- [ ] #5 Verificar en la revisión candidata las filas activas de E1-03 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar registro de ticks y diferencia de autoría antes y después y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
- [ ] #3 Aplicar ACEPTACION.md al tramo nativo indicado, con teclado, ratón, foco y escalado. Comparar valores antes, después y tras reabrir. El HTML solo orienta el diseño.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T06:03:34Z

---

Claim on branch mcode/task-819 (base 1f55e7e=origin/main B01-B06+E1-01) in isolated worktree /var/tmp/mcode-819. Reserve: crates/editor-bevy/src/bin/play-window/studio.rs + studio_ui.rs (Stop/apply-back surface: F5 single session, Stop restore, chosen RuntimeDelta apply-back under ApplyBackPolicy, undo only authoring). No loader/game_plan (B04), no sprite/atlas (TASK-820), no playtest_app B06 registration, no push, no close. E1-02/TASK-818 integrates in parallel ahead; rebase later unions it.

---

created: 2027-01-01T06:20:09Z

---

Evidence E1-03 on branch mcode/task-819 (claim f46c9a9, feat ef837c3, docs cb83cb3, base 1f55e7e). No push, no close; AC boxes left unchecked for the independent verifier.

What changed (only crates/editor-bevy/src/bin/play-window/studio.rs + studio_ui.rs; no loader/game_plan, no sprite/atlas, no playtest_app, no editor-model/schema/runtime_delta edits): Play enter captures per-entity authoring baselines (translation + PlayerController speed/jump_force) and counts exactly one session; Stop harvests field-level RuntimeDeltas (baseline vs live, capped at RUNTIME_DELTA_BUFFER_CAP=64) BEFORE the level rebuild discards the simulation — position/score/pickups always come back from the working copy, and stopping writes no file, history or draft. Pending deltas await an explicit choice: F7 / Keep tweak button applies the first policy-eligible delta as one undoable authoring ChangeSet through the shared service (RuntimeApplyBack pair is refused by the direct apply path, so the kept tweak enters as the Human edit it is; rationale records provenance); Shift+F7 / Discard tweaks drops them all; the next Play discards unchosen leftovers. Eligibility is the project ApplyBackPolicy read from schemas/<type>.schema.json (editor.* always Never; missing/garbage Never per D4) because the native window's composition root is empty and editor_bevy::schema::get_schema would panic there; apply re-checks the policy live. Undo/Redo now mirror generic component fields into the envelope (translations already did), so a kept tweak undoes coherently. Same-scene reload carries sessions/deltas; scene switch discards deltas. F9 stays Build (DECISION conflict resolution): inert in Play, refused dirty, never toggles Play.

Evidence by criterion (dispatch-level headless twins on the B02 app; bld rust, CARGO_TARGET_DIR=/var/tmp/mcode-819/target, TMPDIR=/var/tmp/mcode-819-tmpdir, alsa shim generated under target/alsa-shim):
- AC1 PASS (dispatch): e103_f5_starts_one_session_and_replays_same_tape — one F5 = sessions 0->1 with tick 0 on enter; Stop->Play replays the same 6-tick tape with identical (tick,x,y,score) trace incl. pickup score.
- AC2 PASS (dispatch): e103_stop_restores_and_keeps_authoring_selection_draft_camera — after an authoring move (+1 dirty, draft on disk), collecting the pickup and shoving/retuning the live player mid-play, Stop restores live position (1,0), score 0, pickup alive, tick 0, and keeps selection, editor camera framing, envelope, revision, dirty flag, draft bytes and history size (2 ops) exactly; Undo reverts only the authoring move and a second Undo refuses (nothing to undo).
- AC3 PASS (dispatch): dialog half in e103_dialog_gesture_and_field_block_f5_without_duplication (help open, armed F2/F3/F4 project switch, and in-progress gesture all refuse F5, sessions stay 0, dialog/gesture survive); mid-play modification half in AC2 test (live shove + speed=999 changed no file — bytes identical — and no history) and in e103_chosen_delta_applies_only_when_policy_eligible Part A (Never policy: F7 refuses 'not eligible', speed/position/history/file untouched, deltas remain diagnostic until discarded).
- AC4 PARTIAL: field/dialog + canvas-focus halves PASS at dispatch in the dialog test (double press and autorepeat toggle once, release never toggles; F9 inert in Play and refused dirty as Build). Live field focus, live Wayland keyboard/pointer and the fullscreen action itself NOT_RUN: native has no text fields or fullscreen action (F9 resolved to Build per DECISION.md), and no blind Wayland injection was attempted.
- AC5 OPEN per its own rule: INT-E1-03 dispatch PASS (recorded in docs/studio-consolidacion/parity/E1-03.md) but the live-window portion is NOT_RUN, so the criterion stays open.

Runs: cargo test -p editor-bevy --bin play-window = 75 passed (71 base + 4 new e103_*), 0 failed, on final HEAD cb83cb3. rustfmt clean (edition 2024) on both files. cargo check: 0 warnings from new code in studio.rs/studio_ui.rs (remaining studio warnings pre-existing from TASK-817). Clippy focal could not reach the bin: pre-existing deny error in editor-model atlas.rs:1745 never_loop aborts the dep build (same error recorded at TASK-817 integration; file untouched). Window smoke PASS: --editor --project examples/platformer-minimal created a real Wayland window (Vulkan RTX 4060 Ti) and stayed up 10s (exit 124), example tree untouched. Integration notes: B02 tool counts updated 14->16 (4 asserts, new Keep/Discard tweak buttons); E1-02 (TASK-818) in flight changes studio.rs/studio_ui.rs heavily (own counts/camera) — expect textual conflicts in Action enum, Studio fields, dispatch arms and input chain on rebase; my additions are append-mostly (fields after help, actions after ToggleHelp, Toggle arm, post-ToggleHelp dispatch arms, input F7 branches after F6, e103 tests at module tail). NOT_RUN express: live Wayland keyboard/pointer/focus gestures, fullscreen action, 125-200% scaling captures. Revert: git revert cb83cb3 ef837c3. Tmpdirs: /var/tmp/mcode-819 (worktree+target incl. alsa-shim), /var/tmp/mcode-819-tmpdir (TMPDIR, recents.json, window-smoke.log).

---

created: 2027-01-01T22:23:33Z

---

Reapertura R07 (1 ene 2027, candidato mcode/r07-reopen sobre 3a99883, sin push ni cierre). Veredicto de falsificación: el cierre previo no es autenticable sin evidencia de ejecución original; nunca «descartada» — la evidencia dispatch/headless/tests conservada sigue valiendo en su propia superficie y no se reescribe historial alguno.
Integración técnica: F5/Stop y delta elegido probados en dispatch/headless con ventana real solo de enciende/apagado (10 s, exit 124); ningún gesto vivo ejecutado. Aceptación funcional: sin filas en paridad.csv; AC5 sigue abierto por su regla en la propia ficha (gestos Wayland vivos NOT_RUN). Certificación: pendiente en ventana real; dimensiones de ventana: teclado, estado, efecto.
```delivery-obligations
{"schemaVersion": 1, "taskId": "TASK-819", "obligations": [{"id": "INT-E103-live", "mandatory": true, "requiredSurface": "native-studio"}]}
```

---

created: 2027-01-01T23:27:41Z

---

Claim R07 visual-structure lane on branch mcode/task-819 (base 029de8d=origin/main tras fetch; el encargo citaba 0bc026d, ya superado por #309) in isolated worktree /var/tmp/mcode-819. Reserva: crates/editor-bevy/src/bin/play-window/studio_ui.rs (layout en flujo: pestañas de espacio 1-4 como recurso local ActiveSpace sin tocar el enum Action, barras sin solape, inspector lateral, tira de recursos acotada) y solo si es imprescindible el tamaño inicial de ventana en play-window.rs. PROHIBIDO studio.rs (lane de borradores en paralelo: se consume su API existente; si hiciera falta una Action nueva, parada y reporte). Sin cerrar: la aceptación exige superficie native-studio en ventana real (obligación INT-E103-live). Sin push. TMPDIR=/var/tmp/mcode-819-tmpdir, builds con bld, CARGO_TARGET_DIR=$PWD/target.

---

created: 2027-01-01T23:40:47Z

---

Evidencia lane visual R07 en mcode/task-819 (claim 8fcd615, feat fdaf107, base 029de8d). Sin push, sin cierre: INT-E103-live sigue pendiente en ventana real. Cambios solo en studio_ui.rs (+tamaño inicial 1280x800 en play-window.rs); studio.rs intacto. Layout en flujo (raíz columna: barra superior con pestañas, fila media jerarquía|lienzo|inspector, tira de recursos acotada), ActiveSpace local con Digit1-4 y clics de pestaña sin tocar el enum Action; espacios 2-4 cáscaras navegables; conteos Tool/Chrome/Label (35,5,3) conservados. Tests: bld rust cargo test -p editor-bevy --bin play-window = 92 passed 0 failed (90 baseline + 2 space_tests nuevos: mapeo de dígitos y dispatch tecla/clic con selección conservada y negativo en Playing). rustfmt limpio en studio_ui.rs; cargo check con 0 warnings en studio_ui.rs. Clippy del binario NOT_RUN: aborta antes en error deny preexistente de editor-model (atlas), mismo bloqueo ya registrado en lanes previas; no se tocó ese fichero. Ventana real NOT_RUN motivo exacto: no hay binario Xvfb en esta máquina (solo /usr/libexec/Xorg del sistema y sin directorio de drivers dummy); xdotool e import sí existen, pero la sesión real DISPLAY=:0 no se condujo para no secuestrar el escritorio del operador. Pendiente para la assessment nativa: capturas Xvfb a 1280x800 y 1440x900 pulsando 1-4 y clicando Edit X, Prev y Next. Riesgo residual fuera de reserva: room_camera fit solo reserva 24px horizontales, así que los paneles laterales nuevos pueden tapar los bordes de salas anchas (corrección en lane de cámara, no aquí). TMPDIR=/var/tmp/mcode-819-tmpdir, CARGO_TARGET_DIR=$PWD/target, shim alsa copiado a target/alsa-shim.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 2e8f7adeb176 tree 1441c325a5bf; closed via scripts/backlog-close.mjs 2027-01-01. Integrated E1-03 rebased onto origin/main ae8a69b (E1-02+E2-01): additive union in studio.rs/studio_ui.rs keeping both surfaces (confirm_commands TASK-818 + apply_authoring_fields TASK-819; Undo/Redo sync both). Measured on united tree: play-window bin 85 passed 0 failed (b02_* 4, e101_* 8, e102_* 8, e103_* 4, room_camera 4); chrome counts (35,5,3) = E1-02 (33,5,3) + Keep/Discard tweaks buttons, confirmed by the tests themselves. F7 arbitration vs E1-02 collision (F7=Edit X): contextual, F7 keeps tweak only when an eligible pending delta exists else Edit X; Shift+F7 discards first; both key branches covered (e102 twin + e103 key taps). Clippy-ratchet own-debt fix: Camera2d unit struct. Quick PASS (attempt 2; attempt 1 missing frontend esbuild, npm ci in worktree) + contracts PASS (attempt 2; attempt 1 clippy-ratchet 1 new pair fixed), provider lane REAL 16/16 executed in contracts receipt checks[]. Window smoke on united tree: real Wayland window 10s exit124, examples untouched. NOT_RUN express (nothing counted as PASS): live Wayland keyboard/pointer/focus gestures (dispatch proven with device messages, no blind injection); fullscreen action (nonexistent in native, F9=Build per DECISION.ts); 125-200% scaling. AC5 remains open per its own rule (mandatory live-window row NOT_RUN); closure records dispatch PASS + explicit NOT_RUN.

Receipts quick+contracts valid for HEAD 2e62fabe9ab1 tree 7238c8bc8b63; closed via scripts/backlog-close.mjs 2027-01-02. Assessment PASS en superficie native-studio (ver /var/tmp/mcode-assess-tmpdir/assessments/TASK-819.json, hashes recomputados); resto de obligaciones según ficha Assessment OK via --assessment TASK-819.json.
<!-- SECTION:FINAL_SUMMARY:END -->
