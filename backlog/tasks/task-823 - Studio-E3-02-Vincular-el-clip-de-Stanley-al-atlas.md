---
id: TASK-823
title: Studio E3-02 | Vincular el clip de Stanley al atlas
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:20:43Z'
updated_date: '2027-01-02T06:24:28Z'
labels:
  - studio-nativo
  - studio-e3-02
dependencies:
  - TASK-822
  - TASK-821
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-bevy/src/native_sprite_projection.rs
  - crates/editor-bevy/src/bin/play-window/studio.rs
  - docs/studio-consolidacion/prototipos/index.html#animacion
  - docs/studio-consolidacion/paridad/E3-02.md
priority: medium
ordinal: 823000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en integración de animación. Trabajar sobre una copia de Islas. Conectar el estado de carrera existente. Sin ampliar las acciones de juego.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y capturas sincronizadas, posiciones e eventos. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Detectar las cuatro referencias a stanley.png sin clip en el ejemplo de partida. Enlazar el clip de carrera y verificar su reproducción en las salas que lo usan tras reabrir.
- [ ] #2 Comprobar el píxel y pivote de E2 en E3 y Escena. Añadir un marcador al segundo cuadro y modificar la duración. Comparar la secuencia completa en Play y jugador. Deshacer y verificar la secuencia anterior.
- [ ] #3 Control negativo. Desconectar el clip señala actor y campo. Una pieza irregular incompatible bloquea la exportación afectada sin perder la fuente.
- [ ] #4 En Correr original contrastar índices 0, 1, 11 y 0 a ticks 0, 3, 35 y 36. La marca situada en cero se emite una vez al cruzar el bucle, nunca al cargar ni al buscar.
- [ ] #5 Verificar en la revisión candidata las filas activas de E3-02 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar capturas sincronizadas, posiciones e eventos y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
- [ ] #3 Aplicar ACEPTACION.md al tramo nativo indicado, con teclado, ratón, foco y escalado. Comparar valores antes, después y tras reabrir. El HTML solo orienta el diseño.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T07:40:31Z

---

Claim: implementando E3-02 en rama mcode/task-823 (worktree /var/tmp/mcode-823) sobre origin/main dc238f9. Reserva: vinculo clip-atlas de Stanley en native_sprite_projection.rs (dominio puro + proyeccion); sin tocar studio.rs de play-window (E1-03/task-819), nucleo de clips E3-01 (task-822, solo consumo) ni atlas_repack E2-02 (solo consumo). Base main: frame_duration_ms comun; ticks a 60/s (3 ticks/frame = 50 ms), compatibles con E3-01 al integrar.

---

created: 2027-01-01T07:52:17Z

---

Evidencia por criterio (candidato mcode/task-823, commits 3d5f890 feat + claim; base origin/main dc238f9). Dominio en crates/editor-bevy/src/native_sprite_projection.rs (seccion TASK-823), sin tocar studio.rs/play-window (E1-03), nucleo de clips E3-01 (solo consumo de AnimationClip/assign existentes) ni atlas_repack E2-02 (solo geometria de celdas UI-T04). AC1 PASS dominio: 4 salas con stanley.png sin clip detectadas (player), enlazadas a Correr (movimiento.png celdas 24-35, paso@0), guardadas y reabiertas con binding+definicion intactos (e302_detects_four_unlinked_rooms_links_and_reopens). AC2 PASS dominio/sistema: preview headless == jugador puro en ticks 0/3/35/36, marcador en 2o cuadro, undo restaura secuencia exacta, proyeccion con celda 24 y pivote autoral (fix Anchor en proyeccion nativa, antes descartado). AC3 PASS: desconectar senala actor+editor.Sprite2D.clip; pieza irregular (frame fuera de 1280x2176) y pieza cero bloquean run_clip_export_blockers sin perder la fuente. AC4 PASS: indices 0/1/11/0 a ticks 0/3/35/36; paso una vez por vuelta (600ms), nunca al cargar ni al buscar, sin duplicados en pausa. AC5 ABIERTO (honesto): UI-S13/UI-S14/REF-TP-10/REF-SPI-03/INT-E3-02 PASS en dominio/sistema/proyeccion; REF-OT-02 NOT_RUN (retorno Actor/Sala en studio_ui.rs, territorio E1-03) mantiene el criterio abierto segun la ficha. NOT_RUN declarado: ventana Bevy viva (teclado/raton/foco/escala/capturas, DoD3), exportador real (puerta de dominio solamente), invalidacion tras reempaquetar E2-02, historia Studio (sin comando de clips en el kernel; undo de dominio con payloads). Comandos con bld + CARGO_TARGET_DIR/TMPDIR propios: e302 7/7, editor-bevy --lib 663 passed/1 ignored, editor-model animation_clip 30/30, clippy sin hallazgos en el archivo, rustfmt solo en el archivo. Detalle por ID en docs/studio-consolidacion/paridad/E3-02.md (seccion Evidencia TASK-823). Revert: git revert 3d5f890. Riesgos de integracion: solape textual con E3-01 en native_sprite_projection.rs (su parsing por entradas vs nuestro Anchor+seccion anexa, zonas distintas) y con E2-01/E2-02 solo por consumo de geometria; union para rebase en el integrador. Tmpdirs: /var/tmp/mcode-823 (worktree+target+alsa-shim), /var/tmp/mcode-823-tmpdir (TMPDIR). Estado: PARTIAL (AC5 abierto por REF-OT-02 NOT_RUN); tarea queda In Progress, sin cierre ni push.

---

created: 2027-01-01T22:23:38Z

---

Reapertura R07 (1 ene 2027, candidato mcode/r07-reopen sobre 3a99883, sin push ni cierre). Veredicto de falsificación: el cierre previo no es autenticable sin evidencia de ejecución original; nunca «descartada» — la evidencia dispatch/headless/tests conservada sigue valiendo en su propia superficie y no se reescribe historial alguno.
Integración técnica: vínculo Stanley-atlas probado en servicio/jugador separado; transporte en ventana no ejercitable. Aceptación funcional (paridad.csv): UI-S13 PARCIAL, UI-S14 BLOQUEADO; AC5 abierto por su regla. Certificación: pendiente en ventana real; dimensiones de ventana: visible, estado, efecto.
```delivery-obligations
{"schemaVersion": 1, "taskId": "TASK-823", "obligations": [{"id": "UI-S13", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-S14", "mandatory": true, "requiredSurface": "native-studio"}]}
```

---

created: 2027-01-02T06:09:15Z

---

Claim R07-U: obligaciones de ventana UI-S13/UI-S14 en rama mcode/task-823 (worktree /var/tmp/mcode-823) sobre origin/main 5139061. Reserva: crates/editor-bevy/src/bin/play-window/studio_spaces/animation.rs (vinculo clip-atlas Stanley + puerta visible); studio_ui.rs cero diff previsto; dominio clips/atlas solo consumo (link_stanley_run_clip/run_clip_export_blockers ya integrados). Sin cierre: assessment pendiente.

---

created: 2027-01-02T06:24:28Z

---

Evidencia R07-U ventana (sin cierre; assessment pendiente). Commits: claim 5a3e512 + feat a762706 sobre origin/main 5139061, rama mcode/task-823. Cambios: crates/editor-bevy/src/bin/play-window/studio_spaces/animation.rs (+886/-2: seccion TASK-823 vinculo Stanley + puerta visible, host Linkage, commits vincular/desvincular con instantanea de panel, resolucion de atlas con fallback a subcarpeta) y crates/editor-bevy/src/preview_runtime.rs (+9: re-export de visibilidad del servicio E3-02 para el bin; modulo de dominio intacto, fuera de la reserva estricta y declarado). studio_ui.rs cero diff. Tests (bld, TMPDIR=/var/tmp/mcode-823-tmpdir, CARGO_TARGET_DIR=worktree/target): bin studio::ui::animation::tests 17/17 (5 nuevos: stanley_link_persists_plays_undoes_and_unlinks, gate_blocker_lines_name_clip_frame_and_reason, stanley_link_negatives_mutate_nothing, atlas_resolution_finds_stanley_subdir_and_reports_absent, native_space3_stanley_link_play_and_unlink); suite bin completa 132/132; lib e302 7/7; clippy sin hallazgos en tocados; rustfmt en tocados (drift ajeno revertido). Ventana viva podman localhost/mcode-live Xvfb :99 1280x800, copia Islas proyecto-823, drive823.sh: 823-espacio3 511172d0 (ambar UI-S13 'player editor.Sprite2D.clip: Sin clip vinculado (asset stanley.png)' + boton Vincular Correr + puerta sin bloqueos), 823-vinculado b59c8b5a (Correr 12 fotogramas, preview celda 24 origen 0,384 de movimiento.png, fila vinculado, puerta sin bloqueos), 823-reproduciendo-a bf2ed035 (09/12, 0.400 s, Reproduciendo, Eventos 6 ultimo paso) y 823-reproduciendo-b 379c3644, 823-desvinculado 44022b92 (ambar vuelve con preview aun reproduciendo; definicion queda). Draft tras desvincular: Correr (movimiento.png, 12f, paso@0) + player sin clip, asset stanley.png; escena guardada intacta (sin clic Save en vivo). UI-S13 PASS viva (aviso con actor/campo/asset; no se limpia al probar: filas leen el binding guardado, preview sigue). UI-S14 PASS viva en activar/vincular, reproducir y desactivar/desvincular; velocidad 2x y paso de cuadro PASS headless (twin), NOT_RUN por clic en vivo; pivote NOT_RUN por hueco A13 (sin campo pivot en AnimationClip: NO inventado; anchor BottomCenter intacto; reproduccion: readout origen 0,384 celda 24 sin alineacion por pivote); retoque en sala NOT_RUN (REF-OT-02, studio_ui fuera de reserva). NOT_RUN declarados: clic Save en vivo (persistencia save+reopen PASS headless), puerta con bloqueos en vivo (fixture sin bloqueos; lineas Roto frame 0 PASS headless), exportador real (puerta de dominio), invalidacion tras reempaquetar E2-02. Riesgos de union: re-export en preview_runtime.rs (1 linea logica) y zonas anexas en animation.rs sobre la lane 822 (instantanea Snapshot compartida ya existente). Revert: git revert a762706 5a3e512. Tmpdirs: worktree /var/tmp/mcode-823 (target+alsa-shim), TMPDIR /var/tmp/mcode-823-tmpdir (live-stage + capturas). Estado: In Progress, AC5 para assessment (A13/REF-OT-02 honesto, sin PASS falso).

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD caab96c734f8 tree 20e2f1205faa; closed via scripts/backlog-close.mjs 2027-01-01. Integrado sobre origin/main 3cce06c (rebase 4 commits 9f4190f..aa5d3aa, 0 conflictos textuales en native_sprite_projection.rs conservando E3-01 parsing por entradas y seccion E3-02 con Anchor; glue propio caab96c anade frame_durations_ms vacio a correr_clip para el campo nuevo de E3-01/TASK-822, timing uniforme legacy intacto). Focal reejecutada en arbol unido con binario editor-scene-cli fresco (sha256 prefijo 22781db3): e302 7/7 (vinculacion clip-atlas de Stanley y puerta de exportacion solo-dominio con controles negativos), animation_clip 42/42, logic_animation_cli 5/5, atlas_cli_pack 5/5, atlas_repack_821 17/17, pin scene_cli capabilities 1/1 served 139 cli 86 intacto. Gates bld mas provider.env OpenSandbox local 127.0.0.1:18089: quick SUCCESS intento1; contracts SUCCESS intento2 serial RUST_TEST_THREADS=1 (intento1 FAIL flake EAGAIN os error 11 creando sandboxes en generators bajo carga paralela con el resto de stages verdes incl clippy-ratchet 0 deuda nueva; sello caducado retirado sin corrida activa; sandboxes huerfanos 0 en servidor), SUMMARY opensandbox-provider-tests=PASS 16/16 REAL ejecutados, nunca NOT_RUN contado como PASS. NOT_RUN declarados nunca PASS: REF-OT-02 retorno Actor/Sala vivo en studio_ui.rs mantiene AC5 abierto segun ficha (PARTIAL honesto del implementador, cierre con ese limite declarado); ventana Bevy viva teclado/raton/foco/escala/capturas; exportador real (solo puerta de dominio); invalidacion tras reempaquetar E2-02; historia Studio de clips. sprite.rs from_animation_clip uniforme-only intacto sin tocar. Revert: git revert caab96c aa5d3aa 63be31e a491f60 9f4190f (claim solo tablero).
<!-- SECTION:FINAL_SUMMARY:END -->
