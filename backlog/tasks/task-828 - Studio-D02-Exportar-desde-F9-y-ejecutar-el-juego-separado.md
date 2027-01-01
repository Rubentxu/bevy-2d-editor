---
id: TASK-828
title: Studio D02 | Exportar desde F9 y ejecutar el juego separado
status: To Do
assignee:
  - mcode-goal
created_date: '2026-12-31T17:21:56Z'
updated_date: '2027-01-01T22:23:41Z'
labels:
  - studio-nativo
  - studio-d02
dependencies:
  - TASK-814
  - TASK-818
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-bevy/src/bin/play-window/export.rs
  - crates/editor-application/src/doctor/game_plan.rs
  - docs/studio-consolidacion/paridad/D02.md
priority: high
ordinal: 828000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en distribución del jugador. Usar la plantilla actual y game_plan. Separar atajos del entorno web y preservar el acceso por menú. No publicar una versión.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y manifiesto y trazas de arranque sin árbol fuente. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 F9 nativo y menú construyen en carpeta nueva. El manifiesto identifica revisión, ejecutable y dependencias de ejecución. No incluye credenciales, herramientas de prueba ni rutas locales absolutas.
- [ ] #2 Desde otra ruta con perfil limpio sin Studio, el jugador reproduce la misma escena, cámara de juego y entradas que F5. Cambiar zoom editorial no altera el juego.
- [x] #3 Control negativo. Un PNG ausente, clip inválido o instancia incompatible bloquea F9 con enlace al origen sin impedir guardar el borrador. Corromper un recurso invalida la verificación.
- [x] #4 Verificar desde otra ruta el binario sin Studio ni el árbol fuente. Un clip o material obligatorio sin proyección bloquea la exportación con identidad y motivo, sin bloquear guardar el proyecto.
- [ ] #5 Verificar en la revisión candidata las filas activas de D02 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar manifiesto y trazas de arranque sin árbol fuente y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T09:29:31Z

---

Claim mcode-goal: worktree /var/tmp/mcode-828 branch mcode/task-828 from origin/main 0877070. Terrain: doctor::game_build, play-window/export.rs, package/player run. No push/merge/close.

---

created: 2027-01-01T10:17:03Z

---

Evidence by criterion (worktree /var/tmp/mcode-828, branch mcode/task-828, base origin/main 0877070; commits 8f0afef claim, 2d0bb78 gate, 2b0a99e parity):
AC1 PARTIAL/NOT_RUN live: BUILD-INFO now names revision(=plan fingerprint)+executable+template.sha256+files inventory, no abs paths/secrets/test tools (test d02_valid_clip_builds_clean_manifest_and_verifies; e2e python abs_path_leak False). F9->Build dispatch and menu wiring proven by existing tests (e103_dialog_gesture_and_field_block_f5_without_duplication PASS; export::refuses_export PASS) and CLI e2e builds the same build_game into a new folder. Live key press/menu click in window NOT_RUN (no injection in this env) -> AC1 left open.
AC2 PARTIAL/NOT_RUN live window: shipped folder from platformer-minimal copy run from cwd=/ with env -i HOME=empty profile, no Studio/source tree: RESULT outcome=playing ticks=4 identical to source-scene run with same inputs R,R,J,. (exit 2 both). Editorial EditorViewState inserts only in studio.rs (1904/2460/2469), never player mode. Windowed camera/zoom leg NOT_RUN -> AC2 left open.
AC3 PASS: missing PNG blocks via plan missing_file with entities[...].values.asset route (e2e demo-plataformas copy, no folder); invalid clip blocks via new gate invalid_clip (unit test + e2e on platformer-minimal copy: blocked_plan line names scene/clip/reason, no folder, store byte-identical so save unaffected); incompatible instance (stale pin) + dangling binding gate tests PASS; corrupt shipped resource fails verify_built_folder naming data file (unit test + independent Python recompute e2e).
AC4 PASS (folder level): clip atlas absent from shipped set blocks missing_clip_atlas; mandatory behaviour without player projection blocks mandatory_without_projection (editorial-only twin ships). Binary verified from another route without Studio/source tree (above). Windowed live run NOT_RUN recorded under AC2.
AC5 OPEN by its own rule: INT-D02 row updated in docs/studio-consolidacion/paridad/D02.md with evidence above; NOT_RUN legs (live F9 press, live window camera) keep AC5 open until independent verifier runs them.
Tests (bld, CARGO_TARGET_DIR=$PWD/target, TMPDIR=/var/tmp/mcode-828-tmpdir): cargo test -p editor-application -> lib 233 passed/1 ignored + all integration suites ok (atlas_case_799 5/5 after building sibling bins editor-scene-cli/editor-sdk-server/editor-mcp-server); new d02_* 6/6; play-window bin e103 + export tests PASS; rustfmt clean on edited file; clippy no game_build warnings.
Risks: demo-plataformas does not build on this base for pre-existing reasons (scene version 1 vs 0.1, unresolved scene id, sensor.collision/actuator.emit_signal unsupported for export) - not caused nor fixed here (outside reserve). Placed-instance mandatory omissions excluded from gate (verbatim conversion route); stale pins gated. E3-02 Stanley gate (mcode-823, unintegrated) may overlap clip validation at integration - D02 gate is generic AnimationClip::validate, no dependency on it. verify_built_folder is lib API only (no CLI/F9 wiring yet).

---

created: 2027-01-01T22:23:41Z

---

Reapertura R07 (1 ene 2027, candidato mcode/r07-reopen sobre 3a99883, sin push ni cierre). Veredicto de falsificación: el cierre previo no es autenticable sin evidencia de ejecución original; nunca «descartada» — la evidencia dispatch/headless/tests conservada sigue valiendo en su propia superficie y no se reescribe historial alguno.
Reapertura acotada a obligaciones vivas confirmadas en la propia ficha (sin filas en paridad.csv): Integración técnica: manifiesto/gate F9 y carpeta separada probados (d02_* PASS, jugador headless desde otra ruta idéntico); AC3/AC4 PASS en carpeta se conservan. Aceptación funcional: AC1 (pulsación F9 viva/menú en ventana NOT_RUN) y AC2 (cámara de juego en ventana NOT_RUN) abiertos; AC5 abierto por su regla hasta verificador independiente. Certificación: pendiente solo en esas patas vivas de ventana; dimensiones de ventana: teclado, visible (cámara).
```delivery-obligations
{"schemaVersion": 1, "taskId": "TASK-828", "obligations": [{"id": "AC1-F9-live", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "AC2-camera-live", "mandatory": true, "requiredSurface": "native-studio"}]}
```

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD a803a6181049 tree 3de9419874d0; closed via scripts/backlog-close.mjs 2027-01-01. Integrado en origin/main sobre 39c3107 (rebase limpio, 4 commits a803a61); receipts quick+contracts PASS validos HEAD a803a6181049 tree 3de9419874d0; evidencia D02 reejecutada (d02_ 6/6, editor-application completa, e2e, e103 4/4, e302 Stanley 7/7, opensandbox real 16/16); NOT_RUN declarados AC1/AC2 ventana viva F9/menú y cámara, AC5 abierto por su regla hasta verificador independiente.
<!-- SECTION:FINAL_SUMMARY:END -->
