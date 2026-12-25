---
id: TASK-3
title: Preservar operaciones pendientes ante fallo a mitad de aprobación parcial
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:53Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-0
dependencies:
  - TASK-2
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H0.03
type: task
ordinal: 3000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
No se pierden operaciones aprobadas no ejecutadas ni no seleccionadas ante error.

## Evidencia real requerida
Fault injection sobre la operación segunda de tres, UAT de reintento tras fallo y comparación de ChangeSet antes/después.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-wasm/src/lib.rs#approve_selected_ops_impl

Clave de migración: H0.03 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Si falla la operación k; el cambio pendiente conserva todas las operaciones todavía no aplicadas (incluida la fallida).
- [x] #2 Las operaciones ejecutadas quedan registradas de manera inequívoca o se revierten según contrato explícito.
- [x] #3 Índices duplicados; fuera de rango y orden distinto son rechazados o normalizados antes de cualquier mutación.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Base dejada por TASK-2 (merge PR #200): el restore tras fallo a mitad de apply ya no pierde ops seleccionadas no aplicadas (antes: !indices.contains descartaba la cola seleccionada); la selección se canoniza (sort+dedup) con paridad del kernel partial_apply; el camino de éxito reinserta ops no seleccionadas. Pendiente de esta tarea: caracterización formal + test del restore a mitad de apply (corpus de comandos con fallo en el op k de n), evidencia E2E del payload restaurado y cierre del contrato de atomicidad cross-resource (TASK-4 depende de esto).

Cierre (PR #207, merge fc8a759, CI 12/12 incl. spec E2E en verde): AC1 confirmado en código y en navegador — ante fallo en k, el pendiente restaura fallida + cola seleccionada + no seleccionadas en orden original (approve_selected_ops_impl). AC2: contrato explícito apply-and-record SIN rollback en el path WASM (diverge del kernel partial_apply, que sí revierte con inversos; esa divergencia es la entrada de TASK-4). AC3: sort+dedup y validaciones (vacío, fuera de rango, JSON, permisos) antes de cualquier mutación de escena/dispatch. Nuevo binding read-only get_pending_change_set_ops + forwarding en engine-bridge para inspeccionar el payload restaurado; el spec mid-apply-restore lo ejerce con fault injection vía dispatch real y quedó cableado en CI (paso acotado en el job playwright-smoke). Hallazgos que la primera CI destapó y quedaron corregidos en la misma PR: (1) serde_wasm_bindgen serializaba cada Value::Object como JS Map (leído como {}) — ahora serialize_maps_as_objects(true); (2) bug de producto: dispatch_command_via_kernel perdía el SceneFocus si apply_atomic fallaba (mem::replace sin restaurar; la sesión moría con «No active scene» y snapshot NULL) — ahora el foco se restaura antes de propagar el error, con test nativo dispatch_failure_preserves_scene_focus (RED/GREEN verificado). Evidencia: cargo test -p editor-model transaction 14/14; cargo check wasm32 editor-wasm/editor-bevy; revisión goldfish CONFIRMADO en código (su única corrección, el cableado CI, aplicada). Restos fuera de alcance: undo/redo legacy pierden el foco si fallan (scene_session.rs:219/233, mismo take sin restaurar en error); el error de dispatch no incluye el índice de la op fallida (la UI lo infiere del payload restaurado).
<!-- SECTION:NOTES:END -->
