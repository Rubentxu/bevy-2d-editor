---
id: TASK-264
title: Undo/redo semántico de composiciones
status: Done
assignee: []
created_date: '2026-12-24T13:54:50Z'
updated_date: '2026-12-24T19:34:39Z'
labels:
  - agent-first
  - creative-composition
  - functional-consolidation
dependencies:
  - TASK-263
priority: high
ordinal: 264000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Tratar un ChangeSet aplicado como una unidad de undo/redo sobre el OperationLog existente: revertir una composición completa con una sola operación del usuario, sin rehacer el historial por piezas. Anclas: crates/editor-application/src/changeset_service.rs (undo sobre OperationLog), editor-model operation_log. Sucesora: TASK-248 (Done, no reabrir). Reutilizar core, Bevy y servicios existentes; sin motores, registros ni SDK paralelos; PipelineK local, sin GitHub Actions. Livingstone aplazado. [Creada desde la auditoría técnica Creative Composition (2026-12-24, commit 5dfe6ee); reconciliada vía CLI oficial contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Undo de un ChangeSet de N ops restaura el estado previo exacto en los tres caminos; redo lo reaplica.
- [x] #2 Undo tras una edición posterior ajena al ChangeSet falla tipado sin borrar historial ajeno.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Auditoría 2026-12-24 (ejecutado): el cambio de redo a «aplicar antes de avanzar el cursor» dejó rojo crates/editor-bevy/tests/scene_session_contract.rs:309 (redo_applier_failure_restores_focus_and_stays_recoverable, contrato de TASK-48). La semántica nueva es la correcta; el test no se actualizó. Corrección en TASK-325.
<!-- SECTION:NOTES:END -->
