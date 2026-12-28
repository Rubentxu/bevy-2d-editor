---
id: TASK-698
title: Caracterizar sustitución y restauración exacta de instancias
status: Done
assignee: []
created_date: '2026-12-28T21:40:47Z'
updated_date: '2026-12-28T22:12:22Z'
labels:
  - r26
  - r26-b07
  - instances
dependencies: []
priority: high
ordinal: 698000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b07 · P0 · fuentes: R26-03
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Candidato no reproducido: replace ignora captured_old, contexto puede no resolver cuerpo correcto y batch reutilizar uno.

Propietario funcional: instances. Alcance candidato: crates/editor-bevy/src/processor.rs, crates/editor-bevy/src/transaction_bridge.rs, crates/editor-bevy/src/operation_log.rs, crates/editor-bevy/src/scene_instance_overrides.rs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-507, TASK-509, TASK-677.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/processor.rs#L1679
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/processor.rs#L986
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/transaction_bridge.rs#L139
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/scene_instance_overrides.rs#L563

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Tests de processor/scene_instance_overrides y contrato exact_restore existente; añadir caracterización en propietario.
- Integración de instancias nativa y WASM afectada.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Demostrar A→B, undo byte-equivalente del documento/mapas/overrides, redo y batch con dos refs/revisiones distintas.
- [x] #2 Si falla, resolver cuerpos por ref/revisión y restaurar memento interno exacto; si no falla, conservar comportamiento y explicar evidencia.
- [x] #3 Mantener autoridad de historial TASK-507 y atribución undo TASK-509, sin exponer Restore interno en CommandEnvelope.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada con commit 78cbb82 (verificado en disco por supervisor: processor.rs + transaction_bridge.rs, resolve_asset_body presente). ReplaceInstanceAsset restaura la memento exacta sin resync (undo/redo byte-equivalentes) y resuelve cuerpos por (ref,versión); memento rechazada como entrada pública en frontera directa y batch, carril interno intacto. Evidencia en worktree limpio sobre e9d8a2a (árbol principal roto por WIP ajeno): task698 5, processor 56, overrides 20, transaction 5, scene_command_instances 10, batch_boundary 8 passed con bld. NOT_RUN: tests en árbol principal y WASM/E2E declarados. Los renames LocalId preexistentes excluidos por hunks siguen sin commitear (otra sesión).
<!-- SECTION:FINAL_SUMMARY:END -->
