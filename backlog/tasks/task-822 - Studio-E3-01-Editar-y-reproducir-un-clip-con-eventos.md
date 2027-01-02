---
id: TASK-822
title: Studio E3-01 | Editar y reproducir un clip con eventos
status: In Progress
assignee:
  - '@mcode-goal'
created_date: '2026-12-31T17:20:29Z'
updated_date: '2027-01-02T03:10:54Z'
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
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD cb289f69c050 tree fdd4daa4be17; closed via scripts/backlog-close.mjs 2027-01-01. Integrated TASK-822 E3-01 on origin/main 6f2f1ef: rebase clean (da0f9b2/a760faf/dd95f2d) + glue 2c5f14d (frame_durations_ms literals atlas_repack_821+lumi) + clippy 5149088 + golden cb289f6; HEAD=cb289f69c0501c819d88b5bb25d2cf7c98ddb0ef tree=fdd4daa4be17e0eef6a2ecca21f2b432973461ef7b676801b4f5d32733e44cd0; focal re-run PASS: animation_clip 42/42, logic_animation 4/4, lenses 5/5, logic_animation_cli 5/5, atlas_cli_pack 5/5, atlas_repack_821 17/17 (fresh scene_cli pin), scene_cli 8/8, sprite_regenerate_820 5/5, atlas_packing 18/18, sprite_studio 30/30+7/7, preview_animation 4/4, code_export 28/28, anim_clip_lane_guards 4/4, player_presentation 16/16+1ign, bone_clip_preview 3/3, rig_cli 1/1, rig_service 3/3, prettier clean; gates PASS with receipts quick+contracts valid for HEAD+tree above, opensandbox lane REAL 16/16; NOT_RUN: live native Bevy window rows UI-A01 A02 A03 A04 A06 A10 A11 A12 A13 A15 A16, DoD3 keyboard/mouse/focus/scaling, browser live beyond tsc, REF-ASE-09/REF-TH-03 onion viewer; sprite.rs from_animation_clip uniform-only risk carried from implementer report.
<!-- SECTION:FINAL_SUMMARY:END -->
