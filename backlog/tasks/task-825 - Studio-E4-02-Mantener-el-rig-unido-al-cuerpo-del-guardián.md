---
id: TASK-825
title: Studio E4-02 | Mantener el rig unido al cuerpo del guardián
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:21:14Z'
updated_date: '2027-01-02T06:39:35Z'
labels:
  - studio-nativo
  - studio-e4-02
dependencies:
  - TASK-824
  - TASK-816
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-bevy/src/rig_runtime.rs
  - examples/lumi/animacion-567.md
  - docs/studio-consolidacion/prototipos/index.html#rig
  - docs/studio-consolidacion/paridad/E4-02.md
priority: medium
ordinal: 825000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en ejecución Bevy. Seguir el guardián editado en LUMI con rig_runtime y el cuerpo existente. Evitar otra simulación física y no modificar el control de plataformas.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y trazas de cuerpo y hueso junto a capturas equivalentes. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Una clave editada cambia visualmente el miembro esperado en el tick seleccionado. Comparar posición de anclaje y cuerpo al andar, girar y reiniciar en Play y jugador.
- [ ] #2 Alternar dos instancias del rig conserva la pose de la no editada. Volver a Escena mantiene la selección. Deshacer restaura la pose antes y después de recargar.
- [ ] #3 Control negativo. Quitar rig_studio en una copia hace fallar la comparación aunque el cuerpo se desplace. Detectar doble giro o deriva con un anclaje asimétrico.
- [ ] #4 Equipar solo la segunda instancia. Verificar la pieza vinculada y anclaje mundial al cambiar perfil, reiniciar y exportar. Detectar una pieza desalineada aunque la jerarquía y Ready sean correctos.
- [ ] #5 Verificar en la revisión candidata las filas activas de E4-02 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar trazas de cuerpo y hueso junto a capturas equivalentes y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
- [ ] #3 Aplicar ACEPTACION.md al tramo nativo indicado, con teclado, ratón, foco y escalado. Comparar valores antes, después y tras reabrir. El HTML solo orienta el diseño.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T08:23:51Z

---

Claim on branch mcode/task-825 (base ae8a69b=origin/main B01-B06+E1-01+E1-02+E2-01) in isolated worktree /var/tmp/mcode-825. Reserve: rig attach/deform adherence (rig_runtime projection, slots/skinning consumers, guardian LUMI case). Untouched: E4-01 pose/IK in mcode-824 (consume only), play-window studio.rs (E1-03), atlas/clips E2/E3 lanes, other worktrees. No push, no close.

---

created: 2027-01-01T08:38:41Z

---

Evidence E4-02 on branch mcode/task-825 (claim 96a081b, fix 1e31374, tests 6fe8a2f, base ae8a69b=origin/main). No push, no close; AC boxes left unchecked for the independent verifier. Overall PARTIAL: runtime legs PASS, native-UI and exported-player legs NOT_RUN below.

What changed (reserve only): crates/editor-bevy/src/rig_runtime.rs spawn_one_instance now parents the skinned-mesh entity under the rig root (TASK-825). Bug found by the new witness: studio spawns left the skin unparented at the origin with rig-local deformed vertices, so bones/slots rode the root transform while the skin stayed behind — instance B (stagger root x=220) hand vertex at bevy (55,50) vs pure (275,50), hierarchy correct yet piece misaligned. RED captured pre-fix (5 passed, 1 failed). Standalone skinning::spawn_skinned_mesh contract untouched. New crates/editor-bevy/tests/task825_rig_attached.rs (6 tests, hand-built guardian: asymmetric hand placement offset (12,3) rot 0.4, badge equipped only by skin_b, weight-1 forearm vertex) + evidence section in examples/lumi/animacion-567.md. Untouched: E4-01 pose/IK (mcode-824), play-window studio.rs (E1-03), atlas/clips lanes, other worktrees.

Evidence by criterion (candidate 6fe8a2f; bld rust, CARGO_TARGET_DIR=/var/tmp/mcode-825/target, TMPDIR=/var/tmp/mcode-825-tmpdir, tools/alsa-shim.sh generated in worktree):
- AC1 PASS headless-Play seam, player leg NOT_RUN: edited_keyframe_moves_expected_member_at_tick (reach clip t=500: pelvis body key +40x and forearm rotation 0.9 move the hand anchor to the pure root∘FK∘placement affine; boot member keeps pelvis-relative offset; B bit-identical) + walking_and_turning_body_carries_anchor_and_skin (walk +110 delta on anchor and skin vertex, 90° turn single-application affine, respawn restart exact). Exported-player execution NOT_RUN: flat loader preserves rig_studio as data but spawns no deformation (TASK-814 audit VisualDegradation; loader lane outside reserve). Pixel-GPU 'visual' leg NOT_RUN by declared matrix witness.
- AC2 PASS runtime level, GUI gesture NOT_RUN: alternating_instances_and_undo_restore_pose_across_reload (edit A leaves B local-transform bits identical and vice versa; undo restores A anchor exactly pre-edit, kept B edit intact, and again after SceneDocument serde reload+respawn; selected_instance survives export/reopen). Native Escena-return/history gestures NOT_RUN (history/play-window lanes).
- AC3 PASS: negative_controls_no_rig_and_double_gyro (body entity walks +110 while a rig-less copy exposes 0 RigRoot/0 RigSlot — anchor comparison fails as required; asymmetric anchor matches single placement and differs >0.5 from double-placement and double-root-rotation corruptions).
- AC4 PASS except exported-player leg: equipping_only_second_instance_and_piece_swap_isolation (only B equipped: badge present, hand_b/steel; swapping A skin_skin_b→piece leaves B entities/bits/anchor untouched, profile swap back likewise; badge quad vertex geometrically on pure anchor AND parented under spine — misalignment detector via root-missing corruption drift; document export + fresh-world restart reproduce anchors with selection=B).
- AC5 OPEN per its own rule: matrix below; obligatory rows UI-R16/UI-R17 NOT_RUN keep it open.

Matrix E4-02 (9 rows) on 6fe8a2f:
UI-R16 NOT_RUN (native Piel button/reference overlay; rigid-piece runtime evidence under REF-SPI-12/DB-02). UI-R17 NOT_RUN (native Huesos button/selection gesture; runtime visibility slice under REF-XO2). REF-SPI-11 PASS (per-instance skin/attachment/tint; A swap leaves B bit-identical). REF-SPI-12 PASS (90° turn = single root rotation; 1 and 2 full turns return anchor; double-application corruptions detectable). REF-DB-02 PASS (walk/restart world transforms of linked hand piece in 3 states). REF-DB-03 PASS runtime swap leg (A piece swapped, B piece+anchors preserved; Play-return UI leg NOT_RUN). REF-DB-04 PASS (weight-1 vertex = FK origin rig-local and world at posed tick; pre-fix RED above). REF-XO2 PARTIAL (runtime Visibility::Hidden on skin+slots leaves bone globals and stored deformation unchanged, posed forearm stays posed; UI toggle legs NOT_RUN). INT-E4-02 PARTIAL (equip only second instance, world anchor across profile change/restart/document export, misaligned-piece detector, no-rig + double-gyro controls PASS; exported-player spawn NOT_RUN, loader lane).

Runs (exact): bld rust cargo test -p editor-bevy --test task825_rig_attached 6/6; regressions same invocation family: rig_runtime 4/4, rig_slots 5/5, rig_fk 5/5, skinning_preview 2/2, rig_runtime_incremental 10/10, task567_lumi_animation 5/5 +1 ignored (pre-existing regenerate payload). clippy-ratchet native OK: 1634 warnings, 416 baseline pairs, new=0 increased=0. rustfmt --edition 2024 --check on both touched Rust files clean (repo-wide fmt has pre-existing drift in untouched files; cargo fmt -p editor-bevy collateral was reverted, only rig_runtime.rs + new test kept).

Integration notes: fix is additive parenting inside spawn_one_instance only; despawn paths already despawn the skinned entity explicitly before the root, rollback on spawn error unchanged; actors expecting an unparented skinned entity at scene root would now find it under RigRoot (World queries by component unaffected; GlobalTransform now correctly includes the root). Rebase risk vs E4-01 (mcode-824): disjoint files (rig_runtime.rs vs rig_service/wasm_rig_studio/model rig_studio); E4-01 ops consumed read-only via existing RigStudioState/RigService-surface state shapes — none needed new ops. Revert: git revert 6fe8a2f 1e31374 (claim commit board-only). Tmpdirs: /var/tmp/mcode-825 (worktree+target incl. alsa-shim), /var/tmp/mcode-825-tmpdir (TMPDIR + rig825.patch scratch). NOT_RUN express: native Bevy window Piel/Huesos toggles, keyboard/focus/scaling legs, GPU pixels, exported-player rig spawn, GUI undo/Escena-return gestures, mechanical rig-root↔Enemy-entity binding in preview composition (root now carries skin correctly once placed; binding Enemy→root remains preview lane, animacion-567 hueco 1).

---

created: 2027-01-01T22:23:40Z

---

Reapertura R07 (1 ene 2027, candidato mcode/r07-reopen sobre 3a99883, sin push ni cierre). Veredicto de falsificación: el cierre previo no es autenticable sin evidencia de ejecución original; nunca «descartada» — la evidencia dispatch/headless/tests conservada sigue valiendo en su propia superficie y no se reescribe historial alguno.
Integración técnica: unión rig-cuerpo probada como servicio; sin recorrido visual en ventana. Aceptación funcional (paridad.csv): UI-R16 y UI-R17 BLOQUEADO; AC5 abierto por su regla. Certificación: pendiente en ventana real; dimensiones de ventana: visible, efecto, persistencia.
```delivery-obligations
{"schemaVersion": 1, "taskId": "TASK-825", "obligations": [{"id": "UI-R16", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-R17", "mandatory": true, "requiredSurface": "native-studio"}]}
```

---

created: 2027-01-02T06:10:03Z

---

Reapertura R07 (ventana): claim en rama mcode/task-825 (base 5139061=origin/main, espacio 4 Rigging TASK-824 integrado) en worktree aislado /var/tmp/mcode-825. Reserva: crates/editor-bevy/src/bin/play-window/studio_spaces/rigging.rs (panel Piel/Huesos UI-R16/R17 sobre representacion viva via rig_runtime/RigPreviewState consumido, sin tocar dominio rig). studio_ui.rs preferible cero diff. Prohibidos: sprite_atlas.rs, animation.rs, studio.rs, room_camera.rs. Sin cierre (assessment pendiente).

---

created: 2027-01-02T06:39:35Z

---

Evidencia ventana R07 (TASK-825, sin cierre; assessment pendiente por UI-R16/R17). Rama mcode/task-825 sobre 5139061 (origin/main): claim 3016874, impl 45658c5. Unico archivo: crates/editor-bevy/src/bin/play-window/studio_spaces/rigging.rs (999+/22-). studio_ui.rs cero diff.

Que cambia: SyncRigLive (Command diferido) consume sync_rig_studio/RigPreviewState integrados (sin tocar rig_runtime/dominio) y materializa jerarquia+piezas+malla con la piel parentada bajo RigRoot siguiendo al cuerpo; marcadores amarillos de hueso parentados por hueso (RigLiveMarkers). Boton Piel (UI-R16): oculta piezas+malla y conserva puntos editables visibles; es estado de vista (piel_oculta), no toca documento/revision/piel activa. Bandeja de pieles: RigOp::SetActiveSkin por la via RigService+confirm_commands (documento, envelope JSON y reskin de la representacion coherentes; persiste tras guardar/reabrir, probado). Boton Huesos (UI-R17): oculta marcadores; con huesos ocultos rotar/trasladar/restaurar/flexion IK se bloquean con error legible y documento intacto (sin edicion invisible); seleccionar hueso en lista o con flechas los vuelve a mostrar. Shell acotado a 230px y raiz presentada -140y (solo presentacion) para ver el cuerpo bajo el panel posando. Sin rig: botones erroran Sin rig, cero spawns, JSON intacto.

Verificacion (bld rust, CARGO_TARGET_DIR=/var/tmp/mcode-825/target, TMPDIR=/var/tmp/mcode-825-tmpdir, alsa-shim generado en target): cargo test -p editor-bevy --bin play-window rigging 11/11 (6 previos TASK-824 + 5 nuevos: piel_toggle_hides_skin_keeps_points_and_document, skin_tray_switches_skin_doc_envelope_live_and_saved, huesos_gesture_blocks_invisible_edit_and_list_select_reshows, no_rig_piel_huesos_negative_errors_and_spawns_nothing, live_skin_follows_posed_body_in_representation); binario completo 132/132; task825_rig_attached 6/6; rustfmt --edition 2024 limpio en el archivo; clippy-ratchet native OK 1634 warnings/416 pares baseline, new=0 increased=0 (corregido un doc_lazy_continuation propio). Sin PipelineK completo por encargo.

Ventana real podman localhost/mcode-live Xvfb :99 1280x800 (drive825.sh en tmpdir, binario dev del worktree, fixture guardian con attachments Region y 2 pieles generado solo para la captura, HOME fresco): secuencia completa con hashes distintos por paso en /var/tmp/mcode-825-tmpdir/capturas/r825full-*.png (inicial f2be71e4, rigging e65ff6c3, chest 6241e1ba, posado 52668cf8, piel-oculta 94719c28, piel-visible c3868537, huesos-ocultos de3a7eb5, edicion-bloqueada 7b0b5ecf, huesos-vuelven 950f44dd, editado-tras-huesos 4d195367, piel-dorada 51db02a5, escena 869679d2). Leidos pixel a pixel: posado = chest rot 0.30 con piezas siguiendo al cuerpo inclinado; piel-oculta = solo puntos amarillos, etiqueta Piel: oculta y linea piel oculta (puntos editables); huesos-ocultos = piezas sin marcadores, Huesos: ocultos (edicion bloqueada); edicion-bloqueada = error Huesos ocultos... y rot intacto 0.30 tras ArrowRight; huesos-vuelven = marcadores de vuelta al seleccionar Chest; piel-dorada = Piel activa skin_b, solo piezas dorada+verde siguiendo rot 0.31; escena = seleccion Guardian conservada y rig visible en lienzo.

Estado para assessment: UI-R16 ejecutable en ventana (boton+bandeja+toggle con efecto visible, persistencia de piel activa probada por test; visibilidad de piel es vista local por sesion, no persiste en documento por diseno). UI-R17 ejecutable salvo sub-gesto pulsar la imagen sobre el lienzo para re-entrar desde huesos ocultos: exige enrutado de puntero del lienzo en studio_ui.rs (fuera de reserva, cero diff por encargo) -> obligacion parcial declarada, nunca PASS falso; el resto (ocultar, bloqueo de edicion invisible, re-mostrar al seleccionar en lista) verificado en ventana y test. Pendiente declarado tambien: representacion viva permanece tras salir a Escena (como preview integrada; se resincroniza al volver), binding mecanico raiz<->entidad Guardian sigue siendo presentacion por desplazamiento (raiz -140y solo en esta ventana), malla de piel sin material en el seam integrado (las piezas Region de slot son la piel visible; con el template bipedo por defecto son puntos de 2px).

Riesgos de union: RigPreviewState queda insertado por SyncRigLive en el mundo de la ventana (nadie mas lo posee; al cambiar de escena/proyecto se resincroniza al volver al espacio o queda huerfano hasta entonces); conflictos esperados minimos (un solo archivo; studio_ui intacto). Revert: git revert 45658c5 3016874. Tmpdirs: /var/tmp/mcode-825 (worktree+target con alsa-shim), /var/tmp/mcode-825-tmpdir (TMPDIR, capturas r825full-*, drive825.sh, proyecto-rig825-pristine2). Nada en /tmp.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 565d7c502ccf tree ae3c9d4a4607; closed via scripts/backlog-close.mjs 2027-01-01. Integrado en origin/main sobre 25d5ec6 (E4-01): rebase limpio 4 commits (25879be claim, 4829ccc fix rig_runtime spawn_one_instance parenta la skin bajo RigRoot, 9b3daaf tests task825+animacion-567, 565d7c5 evidence) con 0 conflictos y sin glue (terreno disjunto de E4-01: rig_runtime.rs/task825 frente a rig_service/wasm_rig_studio/engine-bridge; ambos lados conservados). Focal reejecutada en arbol unido (bld rust): task825_rig_attached 6/6, task824_rig_pose 9/9, rig_service 3/3, rig_cli 1/1, rig_parity 5/5, rig_pose_atomicity 6/6, rig_runtime 4/4, rig_slots 5/5, rig_fk 5/5, rig_runtime_incremental 10/10, skinning_preview 2/2, editor-model rig 79/79 y bone_clip 23/23, pin scene_cli 8/8 con editor-scene-cli fresco sha256 8211aa3368da5bc7. Gates bld+provider.env 127.0.0.1:18089: quick SUCCESS (tras npm ci en frontend por esbuild ausente y retiro del sello .quick-start.tree de la corrida propia fallida sin corrida activa); contracts SUCCESS intento1 con SUMMARY opensandbox-provider-tests=PASS 16/16 REAL ejecutados, nunca NOT_RUN contado como PASS. NOT_RUN declarados del implementador (PARTIAL honesto, nunca PASS): UI-R16 boton/bandeja Piel nativos, UI-R17 gesto Huesos nativo, ventana Bevy viva Piel/Huesos/teclado/foco/escala, pixeles GPU, spawn de rig en jugador exportado (loader), gestos GUI deshacer/volver-a-Escena, binding mecanico rig-root<->Enemy en preview. AC5 queda abierto por UI-R16/R17 NOT_RUN segun su regla. Revert: git revert de los 4 commits sobre main.
<!-- SECTION:FINAL_SUMMARY:END -->
