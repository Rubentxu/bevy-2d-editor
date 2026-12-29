---
id: TASK-276
title: >-
  Fuente única de tipos model/protocol: borrar DTOs sombra y espejo
  ApplyBackPolicy
status: Done
assignee: []
created_date: '2026-12-24T15:42:49Z'
updated_date: '2026-12-25T09:19:34Z'
labels:
  - audit-2026-12
  - architecture
  - area:architecture
  - clase:task
  - oleada:audit-2026-12
  - sin-hito
dependencies: []
references:
  - docs/audit-2026-12-architecture.md
priority: high
type: task
ordinal: 276000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgos Alta 1 y 3 de la auditoría de arquitectura: los DTOs de protocol (ValidationReport, RuntimeDelta, ChangeSetSummary, ApplyReceipt, HistoryScope en capabilities.rs:203-257) duplican con otra forma los del modelo (transaction.rs:147, runtime_delta.rs:20, session.rs:46,200) — confusión por nombre garantizada (connascence de nombre/significado/tipo). ApplyBackPolicy está espejado entre editor-model/src/schema.rs:32 y editor-application/src/runtime_delta.rs:38 (+ApplyBackScope:57 sin par), con doc rancia que cita el crate inexistente editor-core (runtime_delta.rs:4-6,33,53). Borrar las copias: protocol re-exporta los tipos del modelo y los traits los usan; fuente única de ApplyBackPolicy en editor-model::schema, application re-exporta.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 No quedan DTOs sombra en editor-protocol con nombre duplicado del modelo (grep limpio) y los tests de protocol+model focales pasan
- [x] #2 ApplyBackPolicy tiene una única definición en editor-model::schema y la doc ya no cita editor-core
<!-- AC:END -->
