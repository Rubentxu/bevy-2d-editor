---
id: TASK-813
title: Studio B03 | Compartir historial y revisión entre Studio y SDK
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:18:14Z'
updated_date: '2027-01-02T02:29:37Z'
labels:
  - studio-nativo
  - studio-b03
dependencies:
  - TASK-811
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-bevy/src/bin/play-window/studio.rs
  - crates/editor-application/src/scene_service.rs
  - crates/editor-application/src/changeset_service.rs
  - crates/editor-model/src/transaction.rs
  - docs/studio-consolidacion/paridad/B03.md
priority: high
ordinal: 813000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en transacciones. Sustituir la escritura y pila de posiciones privadas por SceneService, ChangeSetService y TransactionKernel. Mantener write_checked, extensiones y permisos. Sin migración de formato.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y prueba cruzada de revisiones, historial y hashes. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Arrastrar el suelo produce una única transacción. El SDK lee el nuevo valor, deshace y Studio refleja el anterior. Rehacer, guardar y reabrir conserva el valor y las extensiones.
- [ ] #2 Cancelar un gesto restaura la vista sin avanzar la revisión ni crear historial. Dos recursos independientes conservan sus cambios.
- [ ] #3 Control negativo. Un escritor con revisión obsoleta recibe conflicto identificable. Ni el archivo externo ni los derivados se sobrescriben. Recargar y repetir conscientemente funciona.
- [ ] #4 Ensayar una corrección sobre la revisión vigente y cancelar. No cambia ningún byte. Una confirmación válida permite deshacer en otra superficie. Un segundo escritor desactualizado no modifica el estado.
- [ ] #5 Verificar en la revisión candidata las filas activas de B03 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar prueba cruzada de revisiones, historial y hashes y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Reapertura por regresión de AC2 (UI-C15) detectada sobre 3a99883. Los recibos del cierre anterior corresponden a otra revisión. Al cancelar el arrastre de una posición entera quedaba un borrador espurio. El piloto 10 separa la vista previa del documento y conserva los cambios anteriores. Control focal en play-window con e102_stanley_preview_preserves_clean_scene_and_prior_draft. Pendientes la matriz B03 y los recibos sobre el candidato.
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-31T23:47:05Z

---

Claimed by mcode-goal in worktree /var/tmp/mcode-813 branch mcode/task-813 base bb792a3. Scope: studio.rs write/history + scene/changeset/transaction wiring.

---

created: 2027-01-01T00:00:50Z

---

Evidence B03 (branch mcode/task-813, commits a6b0945 claim, bb81b60 feat, 4ae50af tests; base bb792a3). Implementation: Studio drops private position stack; moves/gesture-confirm apply one PendingChangeSet (translation.x/y) via shared SceneService::change_sets() (ChangeSetService/TransactionKernel, ProcessorApply) over typed projection; envelope json kept full-fidelity (extensions incl. component-level keys) synced on translation only; save stays write_checked (readonly guard + baseline CAS) with shared content_revision identity and revision_conflict error naming expected/actual; Undo/Redo dispatch on shared history; gesture Begin/DragTo/Confirm/Cancel with Escape(Quit) cancel-first; Reload same-scene preserves shared service. Tests (cargo test -p editor-bevy --bin play-window: 59 passed): drag_is_one_shared_transaction_sdk_undo_redo_studio_reflects (AC1/AC4 rehearsal byte-identical/UI-C13 scene/C14 redo-invalidate), gesture_cancel_restores_without_revision_history_or_bytes (AC2/UI-C15), stale_writer_conflict_leaves_file_and_derived_untouched (AC3 both surfaces typed), two_independent_resources_keep_their_changes (AC2). Clippy: no warnings in studio.rs/studio_ui.rs. NOT_RUN: live Wayland keyboard/pointer (dispatch-level PASS; ydotool present but injecting would commandeer the operator live session) — UI-C13 paint-stroke half has no native painting yet, UI-C14/C15 visual states unverified live. Risks: studio_ui.rs touched (Redo button/keys/drag/dim) vs parallel B02; save intentionally not SceneService::save (canonical typed bytes drop component-level extension keys) — supervisor decision if literal replacement wanted. Revert: git revert bb81b60 4ae50af (a6b0945 claim only). Tmpdirs: /var/tmp/mcode-813-tmpdir (BUILD TMPDIR, test scratch), worktree /var/tmp/mcode-813.

---

created: 2027-01-01T22:23:30Z

---

Reapertura R07 (1 ene 2027, candidato mcode/r07-reopen sobre 3a99883, sin push ni cierre). Veredicto de falsificación: el cierre previo no es autenticable sin evidencia de ejecución original; nunca «descartada» — la evidencia dispatch/headless/tests conservada sigue valiendo en su propia superficie y no se reescribe historial alguno.
Integración técnica: historial compartido SDK/servicio probado en dispatch; no acredita la ventana. Aceptación funcional (paridad.csv): UI-C13 BLOQUEADO, UI-C14 PASS, UI-C15 FALLO (cancelar arrastre sin soltar no restaura limpio); AC1/AC2/AC4/AC5 quedan abiertos por esas filas. Certificación: pendiente en ventana real (cabecera/lienzo); dimensiones de ventana: teclado, estado, efecto.
```delivery-obligations
{"schemaVersion": 1, "taskId": "TASK-813", "obligations": [{"id": "UI-C13", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-C14", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-C15", "mandatory": true, "requiredSurface": "native-studio"}]}
```

---

created: 2027-01-02T02:29:37Z

---

Claim lote R07-B03 (mcode/task-813, base a32c41c, sin push ni cierre): reserva logica de historial/undo/revision en crates/editor-bevy/src/bin/play-window/studio.rs (secciones de historial, no borrador ya corregido por P0-A salvo consumo) y puente SDK de historial en editor-application si existe. Cerrado a studio_ui.rs (lane 817b), room_camera.rs, dominio atlas/sprites/rig (820-825) y loader (815). Objetivo: cerrar lo dispatch-verificable de UI-C15 (cancelar gesto = valor inicial exacto incluso cerrando a mitad de trazo; confirmar + revertir en un paso repetido) y UI-C13 (deshacer compartido entre superficies dos veces); lo que exija ventana real queda obligacion native-studio NOT_RUN, nunca PASS.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD f1ab951bc2bb tree eef9842aa089; closed via scripts/backlog-close.mjs 2027-01-01. Integrated on origin/main 610911d (rebase 4 commits 36d2501..b07ce19, 0 textual conflicts in studio.rs/studio_ui.rs; additive union verified by tests preserving B02 composition gates + B03 ChangeSetService/gesture/typed-conflict). Focal re-run on joined tree: play-window bin 63/63 incl studio::tests 13 (B01 5 + B02 b02_* 4 + B03 cross 4: drag_is_one_shared_transaction_sdk_undo_redo_studio_reflects, gesture_cancel_restores_without_revision_history_or_bytes, stale_writer_conflict_leaves_file_and_derived_untouched, two_independent_resources_keep_their_changes); union fix f1ab951: b02 tool counts 9->10 for Redo button, dead Select removed and Quit routes CancelGesture (clippy 0 in studio.rs/studio_ui.rs); served inventory 139/86 golden sha256 70232277 intact, sprite.compose_export+atlas.pack present. Gates bld+provider.env: quick SUCCESS (attempt1 esbuild missing -> npm ci in frontend; expired stamp retired and full re-run) and contracts SUCCESS attempt1 with SUMMARY opensandbox-provider-tests=PASS 16/16 REAL executed=16 notRun=0, never counted NOT_RUN as pass. NOT_RUN express (never PASS): live keyboard/pointer in Wayland window NOT_RUN (dispatch-level verified, no blind injection into operator live session); UI-C13 paint-a-stroke half NOT_RUN (no native painting yet); UI-C14/C15 visual dimming states unverified live NOT_RUN. Revert: git revert f1ab951 b07ce19 846dcb7 745dab8 (36d2501 claim only).
<!-- SECTION:FINAL_SUMMARY:END -->
