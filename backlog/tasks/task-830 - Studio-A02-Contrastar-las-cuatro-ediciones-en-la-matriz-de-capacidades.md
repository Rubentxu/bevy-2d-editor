---
id: TASK-830
title: Studio A02 | Contrastar las cuatro ediciones en la matriz de capacidades
status: To Do
assignee:
  - mcode-goal
created_date: '2026-12-31T17:22:23Z'
updated_date: '2027-01-01T22:23:43Z'
labels:
  - studio-nativo
  - studio-a02
dependencies:
  - TASK-826
  - TASK-819
  - TASK-823
  - TASK-825
  - TASK-828
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - docs/agentic-parity-matrix.md
  - crates/editor-protocol/src/inventory.rs
  - docs/studio-consolidacion/paridad/A02.md
priority: medium
ordinal: 830000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en pruebas de canales. Separar GUI web de nativa en la matriz existente. Seleccionar una operación significativa por espacio, mantener inventario vigente y evitar inferir paridad del catálogo.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y matriz enlazada con casos y resultados por canal. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Comparar mover entidad, regenerar sprite y atlas, editar marcador y cambiar clave por ID en copias equivalentes. Registrar por canal soporte, permiso, persistencia, primer efecto y exportación.
- [ ] #2 Contrastar GUI nativa, web, Rust, CLI, SDK, MCP, WebMCP y Code Mode según disponibilidad. Referenciar revisión y evidencia reproducible. Medir viajes, tiempo y bytes del lote y pasos equivalentes.
- [ ] #3 Control negativo. Inyectar una operación que persiste sin efecto y otra denegada. La matriz distingue ambos casos y deja como NOT_RUN lo no ejecutado.
- [ ] #4 Para cada operación distinguir disponibilidad declarada, probada, no aplicable y pendiente por canal. Verificar un éxito técnico con objetivo incumplido y un conflicto sin cambios. No atribuir a la GUI nativa una prueba web.
- [ ] #5 Verificar en la revisión candidata las filas activas de A02 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar matriz enlazada con casos y resultados por canal y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T16:07:03Z

---

Claimed by mcode-goal in worktree /var/tmp/mcode-830 branch mcode/task-830 base origin/main 39c3107. Scope: contrast the four editions (entity move, sprite+atlas regenerate, marker edit, rig key edit by ID) across declared surfaces (Rust service, CLI, SDK server, MCP, WebMCP catalog, Code Mode allowlist; native/web GUI live execution NOT_RUN declared) on equivalent copies, with persisted-no-effect and denied negative controls, trips/time/bytes measurements, and INT-A02 parity evidence per ID. Consumes E1/E2/E3/E4/A01 as integrated; D02 export leg pending integration in mcode-828 stays NOT_RUN. No production atlas/clips/rig edits, no push, no close.

---

created: 2027-01-01T16:26:01Z

---

Evidence on branch mcode/task-830 (base origin/main 39c3107; claim d492e8c, harness 2e6b7ee, parity doc 3b236d9). No push, no close; AC boxes left unchecked for the independent verifier. Overall PARTIAL by AC5 own rule: dispatch legs PASS, live/browser/sandbox/D02-export legs NOT_RUN below.

What was delivered (reserve only): new crates/editor-application/tests/a02_four_editions_channels.rs (7 tests, consumption only; no production atlas/clips/rig/inventory edits, no doctor/game_build, no install-user/native) + INT-A02 evidence section in docs/studio-consolidacion/paridad/A02.md. docs/agentic-parity-matrix.md untouched (generated; inventory unchanged, generator not re-run needed). MATRIZ.csv INT-A02 left Pendiente (supervisor/verifier owns closure, A01 precedent).

By criterion: AC1 PASS dispatch — move component.set_field, sprite.compose_export, atlas.pack, anim.marker_add paso@250 assigned walk, rig.edit_clip_rotation_key by bone ID, each on 4 equivalent copies (Rust in-process dispatch/service fn, CLI binary, SDK persistent server, MCP stdio), read back independently (stored file / other-channel CLI lists / PNG decode / plan parse); per-channel support/permission/persistence/first-effect/export recorded in A02.md table. AC2 PASS at executable+catalog level — declared matrix pinned (Cli/Sdk/Mcp/CodeMode all five; Gui only set_field/marker/rig-key; WebMcp same three, sprite/atlas host-delivery no-applicable; derived MCP/CodeMode/WebMCP sets asserted); trips=1 dispatch per channel-op (MCP handshake excluded), bytes deterministic per channel (move 253/281, sprite 674 env + 2948 sidecar Rust /704 MCP, atlas 420/439 + 2153 plan Rust, marker 454/478, rigkey 539/574), times in A02.md from the 7/7 run (9.39s under parallel load). Code Mode: derivation contrasted, sandbox execution NOT_RUN (793 lane). AC3 PASS — persisted-no-effect (marker on orphan idle persists+revision advances, assigned walk marker-less, objective FAIL distinct from denial) vs denied (stale revision_conflict exit4 bytes identical CLI+Rust; MCP --read-only permission_denied bytes identical). AC4 PASS dispatch/catalog — declared/proven/not-applicable/pending separated per op; technical-success-objective-unmet and conflict-no-change both executed; no web test attributed to native GUI (native dispatch twins e101/e102/e103 re-run 20 passed on this revision, live window NOT_RUN). AC5 OPEN per its own rule — INT-A02 dispatch PASS recorded with evidence per ID, but obligatory NOT_RUN rows (live Bevy window, WebMCP browser execution, Code Mode sandbox execution, F9 exported-player for E1/E3/E4 pending D02 TASK-828 integration read-only from mcode-828) keep the criterion open.

Counts (bld rust, CARGO_TARGET_DIR=$PWD/target, TMPDIR=/var/tmp/mcode-830-tmpdir, RUST_TEST_THREADS=1): a02 7/7; regressions a01_revision_clients 4, atlas_case_799 5, capability_channels_793 4, logic_animation_cli 5, rig_cli 1, rig_parity 5, sprite_compose_export 4, editor-protocol 31 (12+4+14+1), play-window e10* 20 (65 filtered). Clippy focal aborts on pre-existing base error editor-model/src/atlas.rs:1745 never_loop (TASK-817/819 recorded, untouched) with no findings in the new harness. rustfmt clean on new file (only pre-existing support/mod.rs import-order diff reported, untouched). Gaps in production: none found on the four ops across executable channels; export leg gap is integration ordering (D02 not in base 39c3107), reported not patched. Revert: git revert 3b236d9 2e6b7ee (d492e8c claim only). Tmpdirs: /var/tmp/mcode-830 (worktree+target+alsa-shim), /var/tmp/mcode-830-tmpdir (TMPDIR+probe). Tree clean except ignored.

---

created: 2027-01-01T18:23:28Z

---

Integración sobre origin/main d797610 (D02/D03 ya integrados): rebase limpio de los 4 commits (claim d492e8c→0311ea7, harness 2e6b7ee→b3cfaa8, INT-A02 3b236d9→8fe7b2e, evidencia d2e12af→9e950f5), sin conflictos. Pata F9/jugador E1/E3/E4 re-ejecutada PASS antes del cierre: gate D02 d02_ 6/6 + game_build 10/10; sonda en tmpdir: proyecto con E1 x=42 + E3 paso@250 + E4 clave chest 0.23 exportado con editor-build-cli build (exit 0, BUILD-INFO a625f4e9 sin rutas absolutas), escena enviada conserva los tres efectos, export+verify files_verified=7, jugador separado headless desde cwd=/ RESULT outcome=playing ticks=4 idéntico a fuente (entradas R,R,J,.). Evidencia INT-A02 actualizada en el commit docs propio junto a este comentario. Focal A02 sobre árbol unido, binarios frescos, RUST_TEST_THREADS=1: a02_four_editions_channels 7/7, a01_revision_clients 4, capability_channels_793 4, atlas_case_799 5, sprite_compose_export 4, rig_cli 1, rig_parity 5, logic_animation_cli 5, editor-protocol 31. NOT_RUN restantes declarados (AC5 abierto por su regla, como D02/D03): ventana Bevy viva (gestos, pulsación F9 viva, cámara), WebMCP en navegador, Code Mode en sandbox (lane contracts), escalado 125-200%; plantilla F9 debug no release.

---

created: 2027-01-01T22:23:43Z

---

Reapertura R07 (1 ene 2027, candidato mcode/r07-reopen sobre 3a99883, sin push ni cierre). Veredicto de falsificación: el cierre previo no es autenticable sin evidencia de ejecución original; nunca «descartada» — la evidencia dispatch/headless/tests conservada sigue valiendo en su propia superficie y no se reescribe historial alguno.
Reapertura acotada a obligaciones vivas confirmadas en la propia ficha (sin filas en paridad.csv): Integración técnica: contraste por canal en dispatch/catálogos probado (a02 7/7, pata F9/jugador PASS); AC1-AC4 PASS en dispatch se conservan. Aceptación funcional: AC5 abierto por su regla ante filas vivas NOT_RUN (ventana Bevy viva: gestos/F9/cámara; WebMCP en navegador; escalado 125-200%). Certificación: pendiente solo en esas patas; superficies exigidas por obligación abajo (nativa ≠ web). Nota H1 (búsqueda R07): en /var/tmp/paridad-07-audit «paquete 05» nombra el laboratorio Bevy UI+Feathers y el HTML de referencia (LEEME.md, datos/html.md, datos/laboratorio.md), sin listado de «28 ampliaciones» (0 coincidencias), sin UI01 (0) y con UI02 solo como falso positivo en blob codificado del HTML; en el repo paquete 05/UI01/UI02/28 ampliaciones = 0 y MATRIZ.csv (178 filas, 73 Ausente) mapea todo a tareas 811-831: no procede tarea nueva.
```delivery-obligations
{"schemaVersion": 1, "taskId": "TASK-830", "obligations": [{"id": "AC5-window-live", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "AC5-webmcp-browser", "mandatory": true, "requiredSurface": "web"}]}
```

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 5de2bc1bfec4 tree 578666b7a8cd; closed via scripts/backlog-close.mjs 2027-01-01. Integrado en origin/main sobre d797610 (rebase limpio, 6 commits hasta 5de2bc1 incl. fix clippy propio unnecessary_to_owned x3 sin tocar baselines); pata F9/jugador E1/E3/E4 reejecutada PASS (gate D02 d02_ 6/6 + game_build 10/10, carpeta separada build/export/verify 7 ficheros, RESULT headless identico ticks=4); evidencia focal A02 reejecutada (a02 7/7, a01 4, capability_channels_793 4, atlas_case_799 5, sprite_compose_export 4, rig_cli 1, rig_parity 5, logic_animation_cli 5, editor-protocol 31); gates quick+contracts PASS en serie RUST_TEST_THREADS=1 tras flake ETXTBSY ajeno en game_build paralelo (aislado y en serie 236/236); lane opensandbox REAL 16/16 en contracts; NOT_RUN declarados: ventana Bevy viva (gestos, pulsacion F9 viva, camara y pose rig en ventana), ejecucion WebMCP en navegador, escalado 125-200%, plantilla F9 debug no release; AC5 abierto por su regla ante filas vivas no ejecutadas.
<!-- SECTION:FINAL_SUMMARY:END -->
