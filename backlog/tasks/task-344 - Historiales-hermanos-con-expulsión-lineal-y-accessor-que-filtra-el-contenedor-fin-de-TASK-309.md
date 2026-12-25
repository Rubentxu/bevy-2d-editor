---
id: TASK-344
title: >-
  Historiales hermanos con expulsión lineal y accessor que filtra el contenedor
  (fin de TASK-309)
status: Done
assignee: []
created_date: '2026-12-24T19:31:07Z'
updated_date: '2026-12-25T09:19:54Z'
labels:
  - audit-2026-12-r2
  - performance
  - area:rust
  - clase:task
  - oleada:audit-r2
milestone: m-12
dependencies:
  - TASK-325
references:
  - crates/editor-model/src/operation_log.rs
priority: low
type: task
ordinal: 344000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
TASK-309 convirtió OperationLog a VecDeque, pero asset_operation_log.rs:308 y logic_operation_log.rs:522 siguen expulsando con self.entries.remove(0), coste lineal por inserción al llenarse. El segundo criterio de TASK-309 (acotar las familias por bytes, no solo por conteo) no está implementado. OperationLog::get_log devuelve el contenedor interno (&VecDeque) y eso rompió kernel_legacy_parity.rs:492.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 #1 Los tres historiales comparten una sola implementación de estructura y expulsión
- [ ] #2 #2 Los accesores devuelven una vista (&[T] o iterador), no el contenedor interno
- [ ] #3 #3 Límite por bytes por familia acotado y testeado
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico operation_log 82 + history 8 en verde sobre 2bbc23c. Nucleo BoundedHistory compartido por los tres historiales, limite MAX_HISTORY_BYTES=8MiB, get_log devuelve HistoryView sin filtrar el contenedor. kernel_legacy_parity no ejecutable por alsa-sys preexistente (cubierto via editor-application).
<!-- SECTION:FINAL_SUMMARY:END -->
