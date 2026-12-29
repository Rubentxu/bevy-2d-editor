---
id: TASK-288
title: 'Unificar kernels de ChangeSet: un libro y una instancia por sesión'
status: Done
assignee: []
created_date: '2026-12-24T15:44:31Z'
updated_date: '2026-12-25T09:19:36Z'
labels:
  - audit-2026-12
  - architecture
  - area:architecture
  - clase:enhancement
  - oleada:audit-2026-12
  - sin-hito
dependencies:
  - TASK-276
references:
  - docs/audit-2026-12-architecture.md
priority: medium
type: enhancement
ordinal: 288000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Media 11: dos kernels conviven — ChangeSet<O>/TransactionKernel (editor-model/src/transaction.rs:199,660) y el contrato transaccional PendingChangeSet (pending_change_set.rs:1-45) con excepción legacy admitida — y cada superficie instancia su propio ChangeSetService (changeset_service.rs:405; new() en bin/editor-mcp-server.rs:766, bin/editor-sdk-server.rs:886, playtest_cli.rs:361), fragmentando libro y undo (connascence de significado/ejecución). Un único kernel de propuestas; TransactionKernel pasa a aplicador interno; una instancia por sesión compartida por las superficies de esa sesión.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Hay un solo kernel de propuestas/aplicación y la excepción legacy desaparece o queda aislada como adaptador interno documentado
- [x] #2 Undo semántico y libro coinciden entre superficies de la misma sesión (tests focales changeset/playtest en verde)
<!-- AC:END -->
