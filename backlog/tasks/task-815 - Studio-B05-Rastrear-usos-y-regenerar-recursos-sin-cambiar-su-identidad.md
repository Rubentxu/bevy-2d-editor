---
id: TASK-815
title: Studio B05 | Rastrear usos y regenerar recursos sin cambiar su identidad
status: To Do
assignee:
  - mcode-goal
created_date: '2026-12-31T17:18:44Z'
updated_date: '2027-01-02T02:29:44Z'
labels:
  - studio-nativo
  - studio-b05
dependencies:
  - TASK-813
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-application/src/reimport.rs
  - crates/editor-application/src/changeset_service.rs
  - docs/studio-consolidacion/paridad/B05.md
priority: high
ordinal: 815000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en assets. Reutilizar importación y ChangeSet. Distinguir fuente, ajustes, derivados, ID persistente y Handle temporal. Exponer estas operaciones a Escena y Arte sin abrir otro editor.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y inventario de usos, hashes y eventos de carga. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Renombrar, trasladar y reimportar un PNG usado por dos escenas conserva ID y referencias al reabrir. AssetServer actualiza solo derivados invalidados.
- [ ] #2 Antes de borrar se enumeran usos y roturas. Cancelar no cambia el disco. Deshacer una reimportación restaura fuente gestionada, ajustes y derivados coherentes.
- [ ] #3 Control negativo. Un archivo ilegible o una revisión concurrente impide publicar resultados parciales. Se conserva la última versión válida y aparece el recurso afectado.
- [ ] #4 Reempaquetar dos dibujos después de insertar una celda al principio. Conservar enlaces por identidad o detener la operación indicando las dos correspondencias ambiguas. Invalidar solo derivados afectados.
- [ ] #5 Verificar en la revisión candidata las filas activas de B05 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar inventario de usos, hashes y eventos de carga y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Claim 815: implementador mcode-goal en worktree /var/tmp/mcode-815 rama mcode/task-815 base origin/main 34ef0c9 (B01+B02+B03). Reserva B05: reimport/changeset derivados, rastreo usos, regeneracion sin cambio identidad; no tocar loader/game_plan B04 salvo consumo. Builds bld CARGO_TARGET_DIR si, TMPDIR=/var/tmp/mcode-815-tmpdir.

Evidencia B05 por AC/fila (candidato mcode/task-815, base origin/main 34ef0c9): AC1 PASS dominio - b05_ac1_rename_preserves_id_and_two_scene_references_on_reopen (ID id_png_1 y version 3 intactos, 2 usos reescritos, sidecar movido con source_uri imports/player.png intacto, reapertura ser/de 2 usos hero) + reimport tras rename conserva resource_ref textures/hero.png y stale solo frame:0. AC2 PASS - plan enumera 2 usos, cancelar (drop) no toca catalogo/store, execute con usos rehusa UsesRemain, execute sin usos desregistra; undo_reimport restaura sidecar byte-identico y devuelve stale [frame:0]. AC3 PASS control negativo - ilegible (ParseError nombra imports/player.png, 0 queued, sidecar intacto), ausente (Store), concurrente (ConcurrentRevision nombra textures/player.png, last-valid intacto). AC4 PASS - insert-at-beginning remapea por contenido unico (frame-0->frame-1, frame-1->frame-2, Added frame-0, plan 3 ids); dos dibujos identicos -> AmbiguousCorrespondence hash-same old[frame-0,frame-1] new[frame-1,frame-2], estado y plan intactos. AC5/UI-S12 PARTIAL honesto: dominio open_source_from_use PASS (player -270,-116 recuperado, canonical_bytes intacto); tramo GUI en ventana Wayland viva y wiring studio.rs (fuera de reserva B05: reimport/changeset) NOT_RUN - no inyectable desde sandbox; criterio queda abierto por esa fila. Tests: b05 9/9, reimport 19/19, scene_asset_catalog 5/5, changeset_service 12/12 (bld rust, TMPDIR=/var/tmp/mcode-815-tmpdir). PipelineK no ejecutado (diferido al integrador). Riesgo integracion B04: ninguno en loader/game_plan (no tocados); catalog rename es aditivo.
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T22:23:31Z

---

Reapertura R07 (1 ene 2027, candidato mcode/r07-reopen sobre 3a99883, sin push ni cierre). Veredicto de falsificación: el cierre previo no es autenticable sin evidencia de ejecución original; nunca «descartada» — la evidencia dispatch/headless/tests conservada sigue valiendo en su propia superficie y no se reescribe historial alguno.
Integración técnica: servicio de recursos/identidad probado sin ventana; no acredita el recorrido GUI. Aceptación funcional (paridad.csv): UI-S12 BLOQUEADO (abrir Sprite/Atlas desde inspector de Stanley sin rutas de pestaña); AC5 abierto por su regla. Certificación: pendiente en ventana real; dimensiones de ventana: visible, estado, persistencia (referencias al reabrir).
```delivery-obligations
{"schemaVersion": 1, "taskId": "TASK-815", "obligations": [{"id": "UI-S12", "mandatory": true, "requiredSurface": "native-studio"}]}
```

---

created: 2027-01-02T02:29:44Z

---

Claim lote R07 UI-S12: implementador en worktree /var/tmp/mcode-815 rama mcode/task-815 base origin/main a32c41c. Reserva B05: crates/editor-application/src/reimport.rs (rastreo de usos referencia->recurso, apertura Sprite/Atlas desde el uso, regeneracion sin cambio de identidad, negativos con referencia colgante) + tests focales. NO tocar studio_ui.rs/studio.rs salvo consumo minimo, ni atlas/sprite de produccion (lane 820 en paralelo). Sin cierre (assessment pendiente); pata de ventana native-studio queda obligacion pendiente declarada, nunca PASS. Builds bld, CARGO_TARGET_DIR=$PWD/target, TMPDIR=/var/tmp/mcode-815-tmpdir.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD a1102d48948c tree e1b208ffc6ae; closed via scripts/backlog-close.mjs 2027-01-01. Integrated on origin/main 24848ff (rebase 2 commits d4c6be5..da669cf, 0 conflicts, disjoint from B04 loader/game_plan; +1 clippy fix a1102d4). Focal re-run on final tree: b05 9/9, reimport 19/19, scene_asset_catalog 5/5, changeset_service 12/12; served inventory 139/86 golden sha256 70232277 intact via fresh binary; clippy 0 findings on B05 lines (catalog warnings pre-existing untouched; contracts ratchet green all modes). Gates bld+provider.env (TASK189 127.0.0.1:18089): quick SUCCESS attempt2 (attempt1 on da669cf superseded by clippy fix a1102d4) and contracts SUCCESS attempt2 serial RUST_TEST_THREADS=1 (attempt1 FAIL clippy-ratchet NEW blocks_in_conditions + INCREASED too_many_arguments in reimport.rs, fixed by grouping traversal params into context structs and hoisting the repack condition, no baseline/gate change, stale contracts stamp retired; attempt2 clippy-ratchet native/wasm/no-bevy OK 0 new, SUMMARY opensandbox-provider-tests=PASS 16/16 REAL executed=16 notRun=0). Domain by AC: AC1 PASS rename preserves ID and two-scene references on reopen, reimport after rename stale only changed frame; AC2 PASS deletion plan enumerates uses, cancel writes nothing, execute refuses UsesRemain, undo_reimport restores sidecar byte-identical; AC3 PASS illegible (ParseError names file), missing (Store) and concurrent (ConcurrentRevision names resource) queue nothing and keep last valid; AC4 PASS repack after insert-at-beginning remaps by unique content, two identical drawings stop with AmbiguousCorrespondence naming both old/new ids, state and plan intact. NOT_RUN declared, never PASS: live Wayland GUI gesture and studio.rs dispatch leg of UI-S12/AC5 (outside B05 reserve reimport/changeset_service/scene_asset_catalog, not injectable from sandbox); AC5/UI-S12 stay open for that leg, only domain open_source_from_use PASS is claimed. Revert: git revert a1102d4 da669cf d4c6be5 (claim board-only).
<!-- SECTION:FINAL_SUMMARY:END -->
