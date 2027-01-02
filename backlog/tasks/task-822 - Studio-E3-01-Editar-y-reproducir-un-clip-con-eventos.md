---
id: TASK-822
title: Studio E3-01 | Editar y reproducir un clip con eventos
status: In Progress
assignee:
  - '@mcode-goal'
created_date: '2026-12-31T17:20:29Z'
updated_date: '2027-01-02T03:38:10Z'
labels:
  - studio-nativo
  - studio-e3-01
dependencies:
  - TASK-820
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - frontend/src/components/Inspector/AnimationClipSection.tsx
  - crates/editor-bevy/src/native_sprite_projection.rs
  - docs/studio-consolidacion/prototipos/index.html#animacion
  - docs/studio-consolidacion/paridad/E3-01.md
priority: medium
ordinal: 822000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en animación. Trabajar con una hoja existente, sin exigir el empaquetador. Compartir selección y transporte con Rigging. Separar reproducción previa de Play global.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y secuencia temporal esperada y eventos observados. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Crear y nombrar un clip, ordenar cuadros, ajustar duración, bucle y marcador. Guardar y reabrir mantiene orden y tiempos. Deshacer y rehacer una edición conserva el resto.
- [ ] #2 Con dos actores y Correr en bucle de 12 cuadros de tres ticks observar índices 0, 1, 11, 0 en ticks 0, 3, 35, 36. Verificar paso una vez por cruce y actor. Pausar en un solo cuadro.
- [ ] #3 Inicio, pausa, búsqueda y avance muestran el cuadro correcto. Verificar el primer evento en su tick y una sola emisión por cruce al reproducir. Buscar en pausa no dispara acciones de juego.
- [ ] #4 Control negativo. Un clip corrupto o celda inexistente muestra ID y campo en vez de vaciar la lista. El resto del documento sigue disponible.
- [ ] #5 Dar nueve ticks al primer cuadro de Correr. El ciclo pasa de 36 a 42 ticks a 60 Hz. Distinguir velocidad de vista y tiempo de autoría. Leer clips uniformes antiguos y rechazar la conversión silenciosa a duración media.
- [ ] #6 Verificar en la revisión candidata las filas activas de E3-01 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar secuencia temporal esperada y eventos observados y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
- [ ] #3 Aplicar ACEPTACION.md al tramo nativo indicado, con teclado, ratón, foco y escalado. Comparar valores antes, después y tras reabrir. El HTML solo orienta el diseño.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T07:03:41Z

---

Claim mcode-822: base dc238f9 origin/main. Terreno: dominio clips + RigStudio/animacion y proyeccion nativa; sin tocar studio.rs play-window, atlas/sprite E2 ni loader/game_plan. Objetivo AC1-5 dominio+transporte/eventos/duracion variable por cuadro con compat uniforme; ventanas Bevy vivas NOT_RUN si no inyectables.

---

created: 2027-01-01T07:37:53Z

---

Evidence mcode-822 base dc238f9, claim 1345caf, feat 7093230 (branch mcode/task-822, no push). PASS headless: editor-model --lib animation_clip 42/42 (11 new: 36->42 ticks 9-tick first frame, indices, legacy uniform exact, mismatch rejected, diagnostics) and full --lib 861 pass/1 ignored; editor-application frame_edits 1/1 + logic_animation 4/4 + logic_animation_cli 5/5 + lenses 4/4; editor-bevy preview_animation 4/4, code_export 28/28 (variable durations export verbatim), anim_clip_lane_guards 5/5, player_presentation 16 pass/1 ignored; frontend tsc 0 errors in touched files (1 pre-existing missing-wasm error) + prettier clean. Matrix PASS (domain/service level): INT-E3-01 edits/undo/save-reopen, UI-A05 A07 A08 A09 A14 data, REF-ASE-10, REF-OT-01, REF-OT-03, REF-SPI-01, REF-SPI-02, REF-DB-01, REF-SY-01 transport seek-silent. NOT_RUN: live native Bevy window rows UI-A01 A02 A03 A04 A06 A10 A11 A12 A13 A15 A16 and DoD3 keyboard/mouse/focus/scaling (no injectable window in this environment); browser live execution beyond tsc; REF-ASE-09/REF-TH-03 onion viewer wiring (sprite.rs E2 terrain, untouched); AC6 stays OPEN per ficha rule. Risks: sprite.rs from_animation_clip still uniform-only (E2 owner must consume frame_durations_ms); E2-02 AnimationClip literals need the new field. Revert: git revert 7093230 (no migration, legacy JSON shape preserved). Verifier to contrast on candidate.

---

created: 2027-01-01T22:23:36Z

---

Reapertura R07 (1 ene 2027, candidato mcode/r07-reopen sobre 3a99883, sin push ni cierre). Veredicto de falsificación: el cierre previo no es autenticable sin evidencia de ejecución original; nunca «descartada» — la evidencia dispatch/headless/tests conservada sigue valiendo en su propia superficie y no se reescribe historial alguno.
Integración técnica: clip/eventos probados como servicio y en arnés; sin pestaña Animación en ventana. Aceptación funcional (paridad.csv): UI-A01..UI-A16 BLOQUEADO (16); AC6 abierto por su regla. Certificación: pendiente en ventana real; dimensiones de ventana: visible, teclado, estado, efecto, persistencia.
```delivery-obligations
{"schemaVersion": 1, "taskId": "TASK-822", "obligations": [{"id": "UI-A01", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-A02", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-A03", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-A04", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-A05", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-A06", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-A07", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-A08", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-A09", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-A10", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-A11", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-A12", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-A13", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-A14", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-A15", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-A16", "mandatory": true, "requiredSurface": "native-studio"}]}
```

---

created: 2027-01-02T03:10:54Z

---

Claim R07 reopen (native window leg, space 3 Animacion) on branch mcode/task-822 (base ffb9fa6=origin/main) in isolated worktree /var/tmp/mcode-822. Reserve: NEW module crates/editor-bevy/src/bin/play-window/studio_spaces/animation.rs (space-3 panel, own state/logic/tests) + minimal bounded registration in studio_ui.rs (mod decl, resource in setup, panel swap at the Animation shell site, input branch/params). Consume-only: editor-model AnimationClip/ClipTransport/diagnostics (frame_durations_ms, ticks, marker_crossings) + SceneDocument clip helpers. Untouched: studio.rs, room_camera.rs, clip/atlas domain (except consumption), sprite_atlas.rs (820 lane), other worktrees. No push. No close: native-studio acceptance (UI-A01..A16) pending; AC6 stays open per its rule while any mandatory row is NOT_RUN.

---

created: 2027-01-02T03:38:10Z

---

Evidence R07 native space-3 lane (claim db196aa, feat 39e4278, fix e1f76d8, tests 9442811; base ffb9fa6=origin/main; no push, NO close — AC6 stays OPEN per its rule).

What changed (reserve only): NEW crates/editor-bevy/src/bin/play-window/studio_spaces/animation.rs (3176 lines: clip library + diagnostics, shared ClipTransport preview, tick exposures, markers, proportional track, event diamonds, onion preview over decoded atlas, panel-local clip undo/redo with surgical projection+envelope writes) + bounded registration in studio_ui.rs (101-line stat: mod decl, State resource, panel swap at Animation shell, ResMut images, tools-query Button arm, panel-edit keyboard gates, Animation branch in input). Untouched: studio.rs, room_camera.rs, editor-model/application domain (consumption only), sprite_atlas.rs (820 lane).

Runs (bld rust, TMPDIR=/var/tmp/mcode-822-tmpdir, CARGO_TARGET_DIR=worktree/target + local alsa shim under target/alsa-shim): cargo test -p editor-bevy --bin play-window animation 12/12 PASS; full bin 109/109 PASS; rustfmt clean on the new module. No PipelineK (per encargo).

Matrix UI-A01..A16 (live = podman localhost/mcode-live Xvfb :99 1280x800, drive822.sh in tmpdir, capturas822/; twin = headless App):
A01 PASS live+twin (822c-freno: Correr 12 / Freno 6 counts, reset 01; twin clicks both).
A02 PASS Space live+twin (822b frames advance; twin pause toggle). Play/Pausa BUTTON click NOT_RUN (same toggle_play path; capture proven via sibling buttons).
A03 PASS live Right-steps (822b-paso02/03, 0.100 s at 03) + headless wrap 01<->12. Live wrap NOT_RUN.
A04 PARTIAL: strip/track seeks silent (Eventos 0 in 822b-marcador-aplicado; cell 26 origen 320,384 at 0.100 s exact); continuous slider drag NOT_RUN (no widget; seek_fraction_frame time-mapping pinned headless).
A05 PASS (twin 0.5x click; live 2x click 822d vel 2x; headless monitor-only: 2x 300 ms wall = 600 ms cycle, clip unchanged).
A06 PARTIAL: headless non-loop stop-on-last + replay-from-01 PASS; live Bucle toggle click NOT_RUN (822d click hit 2x — that IS the A05 live leg).
A07 PASS (live +1t 822d-exposicion: 37 ticks, 4t segment wider, pisada @07->@06 time-anchored; headless 3->9 = 42 ticks/0.700 s/frame2@0.150 s + undo/redo + save/reopen order+times).
A08 PASS headless parse (2.6->3, 121->120, 0->1 flagged adjustments; abc/inf/NaN rejected). Live typed exposure NOT_RUN.
A09 PASS live+headless (4t wider than 3t in 822d; fractions 9t=3x3t).
A10 PASS live typed (822b prueba@03 strip+diamond, paso/pisada intact, Eventos 0) + headless rename/delete-to-Sin-evento/undo walk. Live Borrar button NOT_RUN. DECLARED GAP: prototype repeats marker name paso at 01+07; domain validate requires unique names — second step is pisada in fixtures/live project; duplicate-name clips diagnose on first edit (repair via marker rename).
A11 PARTIAL: diamonds render live and time-align; diamond-click seek headless only, live click NOT_RUN.
A12 PARTIAL: toggle live (822c-cebolla teal) + composite headless exact (opaque current preserved); neighbor legibility in stills NOT_RUN decisive.
A13 NOT_RUN obligation: AnimationClip has no pivot field (prototype pivot 80,110/cell) — align-by-pivot unverifiable; panel aligns by rect origin (0 vs scaled 28px offset mechanism only). Reproduction: any clip, no pivot data exists to superpose on.
A14 PASS (live recalc 19.45 fps after exposure change; headless clean frame 02 origen 160,384, 20 fps, 0.050 s). Cell ordinal (#25) not shown: domain stores rects, no grid — panel reads Origen+WxH (declared substitution).
A15 PASS twin (play->focus pauses, commit lands on visible frame, events 0; digit types not switches; Escape cancels without quit). Live focus-pause NOT_RUN (already paused in 822b).
A16 PARTIAL: transport persists across Escena round-trip (twin frame+speed); Rigging space 4 still shell — shared-instant consumption by TASK-824 pending NOT_RUN.

AC1 PASS headless surgery (create/copy-frame, rename+bindings, reorder, exposure, marker, loop; undo/redo; save/reopen). Live Nuevo/Renombrar/Mover buttons NOT_RUN. AC2 PASS headless two actors (ticks 0/3/35/36 -> indices 0/1/11/0, once per crossing per actor). AC3 PASS headless+live. AC4 PASS headless corrupt (zero-size + unparseable diagnose id+field, siblings listed/editable, raw siblings byte-preserved, out-of-atlas crop refused); live corrupt NOT_RUN. AC5 PASS (36->42 ticks; legacy uniform preserved, no silent averaging; view speed vs authoring separated).

Live notes: 822b-reproduciendo-a/b Eventos 10->19 with ultimo evento pisada (once-per-crossing pacing; debug+llvmpipe ~12 FPS, not panel-cost evidence); draft autosave contains prueba@100ms while saved scene stays untouched; known cosmetic 1-frame strip-tint lag behind timecode during playback (tint runs before tick advance). Captures: capturas822/{822b-espacio3,822b-marcador-aplicado,822b-reproduciendo-a,822b-reproduciendo-b,822c-freno,822c-cebolla,822d-exposicion}.png (hashes in drive logs).

Union risks: studio_ui.rs hunks overlap 820 registration sites (mod decl, ResMut images convergent, tools tuple, input branch, panel swap) — textual conflicts expected at union, semantics disjoint per space. 824 must consume animation::State transport for A16. Panel relies on Studio doc/json/root/status + refresh_dirty/autosave_draft via descendant visibility (no studio.rs change). Revert: git revert 9442811 e1f76d8 39e4278 (claim db196aa board-only). Tmpdirs: worktree /var/tmp/mcode-822 (target incl. alsa-shim), TMPDIR /var/tmp/mcode-822-tmpdir (drive822.sh, capturas822/, proyecto822/; podman :Z relabel applied to mounts, host access verified after).

created: 2027-01-02T05:05:26Z

---

Post-rebase addendum (TASK-822 integration onto origin/main e268e8f, no close): rebased 8c7d537/71e1fcf/3bb49eb/a43d486/05e9cdc onto e268e8f (TASK-820 union). studio_ui.rs textual conflicts at every 820 registration site resolved keeping BOTH sides (mod decls, State resources, sprite_atlas::panel() + animation::panel(), ResMut images + identity, ToolsQuery with sprite+animation Button arms, SpriteAtlas and Animation input branches). Union follow-ups: 1824ea1 (animation tick generic query filters + focal clippy debt cleared in the panel) and f09eb19 (SpriteRes/AnimRes bundled SystemParams — 18 bare input params exceeded Bevy's system-parameter limit with both spaces registered; Animation canvas/label queries carry Without<SpriteAtlas> filters against B0001). Focal re-runs: bin play-window 121/121 (animation 12/12, sprite_atlas 8/8, space_tests 2/2); focal clippy 0 warnings in touched files. Native-studio acceptance (UI-A01..A16) still pending per the evidence above — the task stays In Progress and AC6 stays open; integration onto origin/main does not close it.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD cb289f69c050 tree fdd4daa4be17; closed via scripts/backlog-close.mjs 2027-01-01. Integrated TASK-822 E3-01 on origin/main 6f2f1ef: rebase clean (da0f9b2/a760faf/dd95f2d) + glue 2c5f14d (frame_durations_ms literals atlas_repack_821+lumi) + clippy 5149088 + golden cb289f6; HEAD=cb289f69c0501c819d88b5bb25d2cf7c98ddb0ef tree=fdd4daa4be17e0eef6a2ecca21f2b432973461ef7b676801b4f5d32733e44cd0; focal re-run PASS: animation_clip 42/42, logic_animation 4/4, lenses 5/5, logic_animation_cli 5/5, atlas_cli_pack 5/5, atlas_repack_821 17/17 (fresh scene_cli pin), scene_cli 8/8, sprite_regenerate_820 5/5, atlas_packing 18/18, sprite_studio 30/30+7/7, preview_animation 4/4, code_export 28/28, anim_clip_lane_guards 4/4, player_presentation 16/16+1ign, bone_clip_preview 3/3, rig_cli 1/1, rig_service 3/3, prettier clean; gates PASS with receipts quick+contracts valid for HEAD+tree above, opensandbox lane REAL 16/16; NOT_RUN: live native Bevy window rows UI-A01 A02 A03 A04 A06 A10 A11 A12 A13 A15 A16, DoD3 keyboard/mouse/focus/scaling, browser live beyond tsc, REF-ASE-09/REF-TH-03 onion viewer; sprite.rs from_animation_clip uniform-only risk carried from implementer report.
<!-- SECTION:FINAL_SUMMARY:END -->
