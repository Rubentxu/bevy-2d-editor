---
id: TASK-824
title: Studio E4-01 | Editar la pose del guardián mediante RigService
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:21:00Z'
updated_date: '2027-01-02T03:28:55Z'
labels:
  - studio-nativo
  - studio-e4-01
dependencies:
  - TASK-822
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-application/src/rig_service.rs
  - frontend/src/components/RigStudioPanel.tsx
  - examples/lumi/animacion-567.md
  - docs/studio-consolidacion/prototipos/index.html#rig
  - docs/studio-consolidacion/paridad/E4-01.md
priority: medium
ordinal: 824000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en rigging. Abrir rig_studio del guardián en E4. Reutilizar RigService, jerarquía, ranuras y transporte compartido. Conservar pesos, IK y pieles ya presentes.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y comparación de transformaciones locales y globales por instante. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Seleccionar un hueso en árbol o lienzo identifica la misma pieza. Separar pose base y clave. Cambiar rotación, traslación y escala en un instante actualiza la pose evaluada.
- [ ] #2 En Correr verificar pelvis (−1, −26), muñecas derecha (−17, −38) e izquierda (29, −32). Mover solo la derecha dos unidades, comprobar la izquierda al girar y volver a E3 en el mismo instante sin convertir la pista.
- [ ] #3 Cancelar descarta la previsualización. Confirmar una modificación, deshacer, rehacer y reabrir conserva los demás huesos, pesos, ranuras, restricciones y pieles.
- [ ] #4 Control negativo. Un ciclo de parentesco o referencia rota identifica el hueso e impide aplicar la operación sin corromper la pose válida.
- [ ] #5 Diferenciar reposo de clave local, invertir flexión y verificar longitudes en las cuatro cadenas. Ante un objetivo obligatorio fuera del alcance, informar distancia y no persistir la aproximación sin aceptación.
- [ ] #6 Verificar en la revisión candidata las filas activas de E4-01 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar comparación de transformaciones locales y globales por instante y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
- [ ] #3 Aplicar ACEPTACION.md al tramo nativo indicado, con teclado, ratón, foco y escalado. Comparar valores antes, después y tras reabrir. El HTML solo orienta el diseño.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T07:54:08Z

---

Claim mcode-824 (worktree /var/tmp/mcode-824, branch mcode/task-824, base origin/main ae8a69b). Terrain: RigStudio/domain rig + RigService; native studio window rows NOT_RUN until E1-03 surface integrates. Depends on E3-01 (TASK-822, pending on main; implementing against main, union on rebase).

---

created: 2027-01-01T08:21:27Z

---

Evidencia TASK-824 (E4-01) sobre candidato mcode/task-824, base origin/main ae8a69b. Commits: 5be7425 (claim), 8276c90 (feat rig), bb8ec55 (tests). Sin push ni cierre. Terreno: dominio rig + RigService + puente WASM; studio.rs/studio_ui.rs intactos (superficie nativa = E1-03/TASK-819, ver NOT_RUN).

Implementacion por AC:
- AC1: RigStudioState::set_bone_scale + RigOp::SetBoneScale (tercer canal TRS, rechazo pre-escritura de escala cero/no finita); EditClipTranslationKey/EditClipScaleKey junto a la de rotacion. Evidencia: ac1_pose_trs_channels_update_evaluated_pose + ac1_clip_keys_edit_one_instant_per_channel (rotacion mueve descendiente, otra rama intacta; local==override y global==FK; escala x2 duplica distancia hijo; clave editada solo en su instante, vecina intacta).
- AC2: guardián biped (template TASK-567). Reposo FK: pelvis (0,90), muneca der (28.80,81.00), izq (-28.80,81.00); l1=30.60 l2=27.00. Preview +2 hacia hombro Reached error<1e-3 sin persistir; commit mueve solo derecha (distancia 2.0), izquierda bit-identica, pelvis fija, longitudes conservadas; espejo de raiz (-1,1) refleja mundo conservando lado anatomico Side::Left; clip walk: tras editar pose, tracks y sample(100ms) identicos (sin conversion). Las coordenadas de celda de ACEPTACION (pelvis -1,-26 etc.) pertenecen al clip raster Correr de Isla (E3-01/TASK-822 aun To Do en main): NOT_RUN para ese activo, reproducido el equivalente biped. Test: ac2_guardian_move_right_wrist_only.
- AC3: peso/skins/slots/limites preservados tras confirmar; undo/redo por inversos de sobre (revisiones restauradas); reapertura por roundtrip serde del documento; preview descartada sin cambio de revision ni estado; ClearBonePoseOverride restaura un hueso conservando los demas. Test: ac3_confirm_undo_redo_reopen_preserves_rest + despacho puente con undo/redo reales (task824_rig_bridge).
- AC4: control negativo en ac4_negative_cycle_and_broken_reference: ciclo foot_left->foot_left persistido => RigError::Cycle con la cadena, codigo rig_error, mensaje nombra foot_left, sin mutacion; referencia rota ghost_bone => RigError::UnknownBone(ghost_bone); la pose valida sigue operando tras ambos rechazos.
- AC5: SetBoneRest (correccion compartida; en instante con clave manda la clave: mano claveada (-22.11,111.01) identica, reposo (-28.80,81.00)->(-20.82,82.21)); IK por efector (SetIkTargetForGoal), InvertIkBend (area orientada 651.04 -> -651.04, raiz/extremo fijos, codo (3.16,144.80)->(-33.00,108.64)); longitudes enclavadas 4 cadenas (brazos 30.60/27.00, piernas 46.80/36.00) cruzadas con FK; preview fuera de alcance: UnreachableTooFar, alcance 57.60, error 942.40, sin persistir; limite articular ±45° => Limited nombrando forearm_left; FK->IK sin salto (<0.01). Tests: ac5_rest_edit_never_rewrites_keys, ac5_ik_solver_reachability_extremes (REF-SPI-08 (6,2) error 0.000000; distancia 12 alcance 8 error 4.0; origen finito), ac5_ik_chains_bend_limits_and_preview.
- AC6: filas E4-01 en revised candidate: PASS dominio/servicio/despacho = UI-R01(datos), UI-R03(dominio), UI-R04, UI-R05, UI-R06, UI-R08(dominio), UI-R09(dominio), UI-R10, UI-R11, UI-R12, UI-R13, REF-SY-02, REF-SY-03, REF-SPI-04, REF-SPI-05, REF-SPI-06(datos), REF-SPI-07, REF-SPI-08, REF-SPI-09, REF-SPI-10, REF-MO-01, REF-MO-02, INT-E4-01(dominio). NOT_RUN (criterio abierto): UI-R02 (picking en lienzo/zoom ventana Bevy viva), UI-R07/UI-R14/UI-R15 en superficie nativa (Base, flecha de flexion, tira de transporte: la ventana Bevy viva no es inyectable aqui; superficie nativa pertenece a E1-03), REF-XH1, REF-XS1 (boton Base nativo), Playwright de navegador (sin cambio de panel: controles nuevos solo por puente; despacho ejecutado nativamente sobre las mismas funciones wasm en task824_rig_bridge), coordenadas Correr/Isla (depende TASK-822 no integrado en main). Promocion de controles al RigStudioPanel: no realizada, declarada.

Comandos (worktree, CARGO_TARGET_DIR=$PWD/target, TMPDIR=/var/tmp/mcode-824-tmpdir, bld):
- cargo test -p editor-application --test task824_rig_pose: 9 passed.
- cargo test -p editor-bevy --test task824_rig_bridge: 1 passed (preview error 930.56).
- Regresion: editor-application rig_service/rig_cli/rig_parity/task762 = 1+5+3+3 ok; editor-bevy rig_service_path/rig_fk/rig_ik/rig_pose_atomicity/rig_studio_command = 5+1+6+3+2 ok; editor-model --lib rig 79 ok, bone_clip 23 ok.
- cargo check editor-model+editor-application ok; check -p editor-bevy --lib --target wasm32-unknown-unknown ok; clippy en ficheros tocados sin avisos nuevos (4 preexistentes fuera de mis lineas); rustfmt en ficheros tocados ok (fmt global --all ya tenia 174 ficheros divergentes en main, no tocados aqui); tsc frontend: unico error modulo wasm generado ausente en worktree limpio (preexistente), prettier engine-bridge.ts ok.

Reversion: git revert 8276c90 bb8ec55 sobre mcode/task-824 (o descartar la rama; sin push). Union pendiente: TASK-822 (clip Correr/formato clips) y superficie nativa TASK-819 (mcode-819) consumiendo SetBoneScale/SetBoneRest/IK por efector. tmpdirs creados: /var/tmp/mcode-824-tmpdir (evidencia/shim no; shim alsa dentro de target/), worktree /var/tmp/mcode-824. Nada borrado.

---

created: 2027-01-01T22:23:39Z

---

Reapertura R07 (1 ene 2027, candidato mcode/r07-reopen sobre 3a99883, sin push ni cierre). Veredicto de falsificación: el cierre previo no es autenticable sin evidencia de ejecución original; nunca «descartada» — la evidencia dispatch/headless/tests conservada sigue valiendo en su propia superficie y no se reescribe historial alguno.
Integración técnica: RigService probado fuera de ventana; sin pestaña Rigging en ventana de producto. Aceptación funcional (paridad.csv): UI-R01..UI-R15 BLOQUEADO (15); AC6 abierto por su regla. Certificación: pendiente en ventana real; dimensiones de ventana: visible, teclado, estado, efecto, persistencia.
```delivery-obligations
{"schemaVersion": 1, "taskId": "TASK-824", "obligations": [{"id": "UI-R01", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-R02", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-R03", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-R04", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-R05", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-R06", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-R07", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-R08", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-R09", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-R10", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-R11", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-R12", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-R13", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-R14", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-R15", "mandatory": true, "requiredSurface": "native-studio"}]}
```

---

author: mcode-goal
created: 2027-01-02T03:09:21Z

---

Claim mcode-824 R07 (worktree /var/tmp/mcode-824, rama mcode/task-824, base origin/main ffb9fa6). Reserva lane espacio 4 Rigging: modulo NUEVO crates/editor-bevy/src/bin/play-window/studio_spaces/rigging.rs (panel+tests) + registro minimo en studio_ui.rs (decl, recurso RiggingState en setup, brazo input/tools). Solo consumo de RigService/RigOp/dominio rig_studio; prohibidos studio.rs, room_camera.rs, dominio rig/bone_clip salvo consumo, sprite_atlas.rs, animation.rs y otros worktrees. Sin push ni cierre: aceptacion native-studio (UI-R01..R15, AC6) pendiente de verificacion independiente.

---

author: mcode-goal
created: 2027-01-02T03:28:55Z

---

Evidencia R07 espacio 4 Rigging (sin cierre; aceptacion native-studio pendiente). Candidato mcode/task-824 sobre origin/main ffb9fa6: ae28d1b claim + d52cd30 feat, sin push. Modulo nuevo crates/editor-bevy/src/bin/play-window/studio_spaces/rigging.rs (+1056: panel, estado, 6 tests propios); studio_ui.rs +66/-3 solo registro (decl, RiggingState en setup, rigging_shell() en vez de shell Rigging, brazo en input/tools). studio.rs/room_camera.rs/dominio rig intactos (solo consumo RigService/RigOp).

Que hace: en Rigging (tecla 4), lista de huesos del guardián (nombre+id, seleccionada en teal), lectura evaluada (padre, rot efectiva, ambito, mundo FK), botones Rot +-0.01, X/Y +-1, Modo Pose/Clave, Base, Restaurar punto, Invertir flexión; teclado flechas (arriba/abajo hueso, izq/der rotación, Shift x10). Cada ajuste = RigOp por RigService confirmado como transacción SetRigStudioState (historial compartido, undoable); clave rig_studio del envelope JSON resincronizada desde el documento tras commit/undo (Save conserva el rig). Rechazo = error en panel, documento intacto.

Verificación: bld, CARGO_TARGET_DIR=$PWD/target, TMPDIR=/var/tmp/mcode-824-tmpdir, alsa-shim via tools/alsa-shim.sh. cargo test -p editor-bevy --bin play-window rigging = 6 passed (lista+click chest; flechas chest 0.23 con coherencia doc=JSON=readout y descendiente movido; clave walk key01 sin tocar pose; negativo ghost conserva revision; sin-rig panel vacío sin mutar; undo restaura reposo). Suite completa bin = 103 passed. rustfmt --check limpio en tocados. Clippy bin focal (RUSTFLAGS -A never_loop) Finished, 0 hallazgos en tocados; --tests bloqueado por denies preexistentes ajenos (scene_instance_resync, logic_evaluator), no tocados. Sin PipelineK (puerta del integrador).

Ventana viva (podman localhost/mcode-live, Xvfb :99 1280x800, nunca DISPLAY del host; proyecto rig824 = copia de examples/lumi/gui/project con project.json minimo): drive-rig-final3.sh: tecla 4, clic Chest (284,166), 23 pulsaciones Rot+01 -> log 'studio: rig pose chest rot 0.01..0.23' rev=6eaa974b, clic Save rev=e8cd13a8. Capturas en /var/tmp/mcode-824-tmpdir/live/capturas/: rig824c-escena.png 1c8b57c1, rig824c-rigging.png fff84a2a (17 huesos, pelvis rot 0.00 mundo (200.0,-140.6)), rig824c-chest.png 09c7b95d (chest, padre spine_0, rot 0.00), rig824c-pose023.png a3f0e820 ('chest · rot 0.23 rad · pose · mundo (200.0,-125.2)', 'pose chest rot 0.23 aplicado'), rig824c-guardado.png eecc6793. Leido de vuelta en el JSON guardado: instancia seleccionada biped_rig_default_instance con unico override chest rotation_rad=0.23000003; molino_inst intacta. Pata teclado viva adicional (drive-rig-final.sh, primer clic errado documentado y corregido por escaneo de pixeles): 23x ArrowRight -> pelvis rot 0.23 aplicado y guardado.

Huecos por fila (nunca PASS falso; AC6 sigue abierto): UI-R01 visible PASS viva, ciclo teclado implementado sin ejercitar en vivo; UI-R02 seleccion espacial en lienzo/zoom NOT_RUN (sin picking en canvas, el shell ocupa el centro); UI-R03 NOT_RUN para Correr/Isla (depende TASK-822; botones X/Y presentes sin ejercitar); UI-R04 clave key01 PASS headless, en vivo patrulla/Correr NOT_RUN (sin transporte); UI-R05 Reposo-editable AUSENTE en panel (sin boton Modo Reposo; Base solo lectura textual de reposo); UI-R06 precedencia pose/clave PASS headless, reposo pendiente; UI-R07 Base textual PASS, overlay de lineas violeta pendiente; UI-R08 Restaurar punto implementado (=ClearBonePoseOverride) sin ejercitar en vivo; UI-R09 IK por cadena AUSENTE (sin toggles); UI-R10/R11/R12/R13 IK por arrastre/anillo/transporte pending (sin infraestructura en lienzo); UI-R14 Invertir flexión implementado (InvertIkBend) sin ejercitar (efector lumi no confirmado); UI-R15 transporte de poses AUSENTE. AC1 parcial (arbol si, lienzo no), AC2 NOT_RUN Correr (equivalente biped/lumi vivo), AC3 PASS headless+save/readback vivo (reapertura en app no ejercitada), AC4 PASS headless (ciclo ya cubierto en lane previo integrado), AC5 parcial (Base textual; Reposo/IK ventana pending; dominio previo integrado).

Riesgo union 820/822: studio_ui.rs concentrará conflictos textuales en tupla Query de tools (mi allow type_complexity), bloque de params de input y rama else-if de espacios (cada lane su brazo); studio_spaces/ son ficheros distintos sin conflicto. Revert: git revert d52cd30 ae28d1b. Tmpdirs: /var/tmp/mcode-824 (worktree+target+alsa-shim), /var/tmp/mcode-824-tmpdir (TMPDIR, live/ con capturas+proyecto-rig824+drives, clippy-focal*.log). Nada en /tmp por mano.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 57744ea9463b tree d8651f64c36f; closed via scripts/backlog-close.mjs 2027-01-01. Receipts quick+contracts valid for HEAD 57744ea9463b tree d8651f64c36f; closed via scripts/backlog-close.mjs 2027-01-01. Integrated on origin/main 8460764: rebase 5 commits (340063d..55f3965) 0 conflictos textuales (engine-bridge conserva ambos lados: repack TASK-821 + superficie rig TASK-824; sin glue, BoneClip intacto frente a E3-01) + fixes clippy propios 35bb37f/4a394df/57744ea (FRAC_PI_4, Copy sin clone, allow too_many_arguments en rig_studio_set_rest patron wasm del repo, literal SceneDocument; ratchet native 0 nuevas, baseline intacto). Focal reejecutada en arbol unido: task824_rig_pose 9/9, task824_rig_bridge 1/1, rig_service 3/3, rig_cli 1/1, rig_parity 5/5, task762_rig_key_edit 3/3, bone_clip_preview 3/3, rig_service_path 3/3, rig_fk 5/5, rig_ik 1/1, rig_pose_atomicity 6/6, rig_studio_command 2/2, editor-model rig 79/79 y bone_clip 23/23, pin scene_cli 8/8 con editor-scene-cli fresco sha256 bbe27f2ecc8194cc. Gates bld+provider.env 127.0.0.1:18089: quick SUCCESS post-fix; contracts SUCCESS intento4 serial RUST_TEST_THREADS=1 (intento1 FAIL clippy-ratchet 5 pares nuevos propios; intento2 FAIL flake EAGAIN os 11 en lane generators con resto verde y reintento aislado generators --ignored 5/5; intento3 stages verdes con SUMMARY lane PASS pero mint rechazado por sello start caducado run-1798806365 head 55f3965, retirado sin corrida activa; intento4 PASS) con SUMMARY opensandbox-provider-tests=PASS 16/16 REAL ejecutados, nunca NOT_RUN contado como PASS. NOT_RUN declarados del implementador, nunca PASS (PARTIAL honesto): UI-R02 picking en lienzo/zoom ventana Bevy viva; UI-R07/UI-R14/UI-R15 superficie nativa (boton Base, flecha de flexion, tira de transporte; E1-03); REF-XH1; REF-XS1 boton Base nativo; Playwright de navegador (despacho ejecutado nativamente en task824_rig_bridge; promocion al RigStudioPanel no realizada); coordenadas Correr/Isla de ACEPTACION (reproducido el equivalente biped del guardian); ventana Bevy viva teclado/raton/foco/escala. Revert: git revert de los 8 commits sobre main.
<!-- SECTION:FINAL_SUMMARY:END -->
