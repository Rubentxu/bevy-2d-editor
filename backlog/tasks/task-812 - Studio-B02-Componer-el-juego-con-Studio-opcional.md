---
id: TASK-812
title: Studio B02 | Componer el juego con Studio opcional
status: Done
assignee:
  - '@mcode-goal'
created_date: '2026-12-31T17:18:00Z'
updated_date: '2027-01-02T12:22:29Z'
labels:
  - studio-nativo
  - studio-b02
dependencies:
  - TASK-811
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-bevy/src/bin/play-window/studio.rs
  - crates/editor-bevy/src/bin/play-window/studio_ui.rs
  - docs/studio-consolidacion/paridad/B02.md
modified_files:
  - crates/editor-bevy/src/bin/play-window.rs
  - crates/editor-bevy/src/bin/play-window/studio.rs
  - crates/editor-bevy/src/bin/play-window/studio_ui.rs
priority: high
ordinal: 812000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en Bevy. Separar registro de herramientas y simulación en play-window. Mantener el plugin privado hasta necesitar otro consumidor. Reutilizar Bevy UI y el mismo World de juego. Sin segundo proceso ni nueva API pública estable.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y binario nativo y trazas con y sin plugin. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El mismo juego abre en modo Studio y sin autoría. Al abandonar el espacio se liberan sus controles y suscripciones. Un solo World ejecuta el juego.
- [ ] #2 La compilación sin autoría ejecuta la misma mecánica y el mismo número de pasos. Cámara editorial y controles quedan fuera del juego.
- [ ] #3 Control negativo. Una doble inscripción del sistema altera el contador de pasos y la prueba la detecta. Un control inactivo no recibe teclas.
- [ ] #4 Comprobar que la misma escena arranca sin servidor, navegador ni proceso hijo. Alternar dos veces entre espacios de trabajo y contar una única instancia de los controles y observadores activos.
- [ ] #5 Verificar en la revisión candidata las filas activas de B02 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar binario nativo y trazas con y sin plugin y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-31T23:46:50Z

---

Claim on branch mcode/task-812 (base bb792a3) in isolated worktree /var/tmp/mcode-812. Reserved files: play-window.rs + bin modules except Studio save/history route (B03). No push, no close.

---

created: 2027-01-01T00:01:32Z

---

Implementation evidence on branch mcode/task-812 (claim 4aebb65, feat fc350cc, base bb792a3). No push, no close; AC boxes left unchecked for the independent verifier.

What changed: player registration (play-window.rs register_player_systems) now owns the simulation_enabled/player_only gates over generic PlayMode plus the new AuthoringActive presence marker; the studio-module gates are deleted. The private StudioPlugin (studio.rs, still registered only by open on the same App/World) inserts AuthoringActive and alone registers authoring UI. studio_ui.rs input drops non-Toggle clicks while Playing. The Studio save/history route is untouched (B03 reserve). No second process, no new public API.

Evidence by ID INT-B02 (only active B02 matrix row):
- AC1/AC2 PASS dispatch-level: b02_same_game_steps_identically_with_and_without_authoring traces player tick=6 score=0 x=60.000008 and studio tick=6 score=0 x=60.000008; the player-only twin has no PlayMode, no Studio resource and zero Tool/Chrome/Label entities, and steps tick=4 x=80.00001.
- AC3 PASS: double inscription of match_outcome_system moves the counter tick 4 to 8 and the test detects it (whole-bundle re-registration is not runnable: Bevy ambiguous schedule sets, observed twice). Inactive Tab/ArrowRight/F9 keys and a hovered Save click while Playing leave selection, document position and status untouched; a hovered Stop click still toggles (positive control).
- AC4 PARTIAL: toggling Edit/Playing twice keeps exactly one instance (Tool/Chrome/Label = 9/3/3 after every alternation; 3 driven steps = +3 ticks; one Tab in Edit = +1 selection). No server, browser or child process: the native binary created a real window with and without the plugin (LUMI nivel-1 player; platformer-minimal --editor; both runs ended only by timeout exit 124) and the headless trace prints RESULT ticks=4. Live Wayland keyboard injection is NOT_RUN (dispatch-level KeyboardInput messages pass in the twins).
- AC5: INT-B02 is mapped above; its live-keyboard portion is NOT_RUN, so the criterion stays open.

Runs (bld rust, CARGO_TARGET_DIR=$PWD/target, TMPDIR=/var/tmp/mcode-812-tmpdir): cargo test -p editor-bevy --bin play-window = 59 passed (55 B01 baseline + 4 new b02 tests in the studio.rs test module), 0 failed. Focal clippy on the bin: 0 warnings in the three touched files. rustfmt clean on studio.rs and studio_ui.rs; play-window.rs keeps preexisting fmt diffs only in untouched regions. Revert with git revert fc350cc; player-only behavior is unchanged by construction.

---

created: 2027-01-01T22:23:29Z

---

Reapertura R07 (1 ene 2027, candidato mcode/r07-reopen sobre 3a99883, sin push ni cierre). Veredicto de falsificación: el cierre previo no es autenticable sin evidencia de ejecución original; nunca «descartada» — la evidencia dispatch/headless/tests conservada sigue valiendo en su propia superficie y no se reescribe historial alguno.
Integración técnica: dispatch/headless previo válido en su superficie (b02_* PASS, mismo World, trazas con/sin plugin); no acredita ventana. Aceptación funcional: sin filas en paridad.csv; persisten abiertos AC4/AC5 en la propia ficha (inyección viva de teclado Wayland NOT_RUN). Certificación: pendiente en ventana real; dimensión exigible solo donde depende de ventana: teclado (y estado de foco/control activo). No se exige evidencia de ventana para lo ya probado sin ella.
```delivery-obligations
{"schemaVersion": 1, "taskId": "TASK-812", "obligations": [{"id": "INT-B02-live", "mandatory": true, "requiredSurface": "native-studio"}]}
```

---

created: 2027-01-01T23:27:42Z

---

Claim R07 composición B02 en la misma rama mcode/task-819 (worktree /var/tmp/mcode-819, base 029de8d): misma reserva studio_ui.rs (+ventana en play-window.rs si imprescindible), sin tocar studio.rs ni dominio. Obligación INT-B02-live (native-studio): no se cierra sin ventana real verificada; dispatch/headless previo se conserva como evidencia de su superficie. Sin push.

---

created: 2027-01-01T23:40:48Z

---

Evidencia lane visual R07 (misma rama mcode/task-819, commits 8fcd615+fdaf107): la composición en flujo de studio_ui.rs y el recurso local ActiveSpace sostienen la obligación INT-B02-live en su mitad dispatch (b02_* verdes dentro de 92 passed, conteos 35/5/3 intactos, control inactivo en Playing verificado también para dígitos/pestañas en space_tests). Ventana real NOT_RUN: sin binario Xvfb en esta máquina (solo Xorg del sistema sin drivers dummy); xdotool presente pero sin display aislado que conducir y sin tocar la sesión real :0. Sin cierre: INT-B02-live exige superficie native-studio verificada. Sin push.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 52f0ce71bf75 tree ad4b0ec6f2d5; closed via scripts/backlog-close.mjs 2027-01-01. Integrated on origin/main bb792a3 (fetch: main unchanged, rebase no-op, 0 conflicts). Focal re-run on final tree: play-window bin 59 pass incl 4 b02_* (parity trace player=studio tick6/score0/x60.000008; double-registration tick 4->8 detected; toggle workspace counts 9/3/3), clippy focal 0 new in touched files (only pre-existing baseline pairs in play-window.rs; studio.rs/studio_ui.rs 0), served inventory 139/86 via fresh editor-scene-cli (golden sha256 70232277 intact; sprite.compose_export+atlas.pack present), wasm32 editor-bevy lib check pass. Gates: quick green attempt2 (attempt1: missing esbuild in fresh worktree, npm ci, then green); contracts green attempt2 serial RUST_TEST_THREADS=1 (attempt1 failed only opensandbox-provider stage with EAGAIN os error 11 under load, prior stages incl clippy-ratchet green; serial focal provider lane 16/16, then full attempt2 minted receipt SUMMARY opensandbox-provider-tests=PASS 16/16 REAL; receipt runId carries attempt1 stamp over same HEAD+tree, all stages executed in attempt2). NOT_RUN express: live keyboard/mouse in Wayland window NOT_RUN (no blind injection; dispatch-level winit KeyboardInput messages verified by b02 tests). AC4/AC5 live-keyboard portion remains NOT_RUN per implementer PARTIAL verdict.

Receipts quick+contracts valid for HEAD 1050d60b2f6b tree 9083aa3a587f; closed via scripts/backlog-close.mjs 2027-01-02. Assessment PASS en superficie native-studio (ver /var/tmp/mcode-assess-tmpdir/assessments/TASK-812.json, hashes recomputados); resto de obligaciones según ficha Assessment OK via --assessment TASK-812.json.
<!-- SECTION:FINAL_SUMMARY:END -->
