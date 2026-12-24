---
id: TASK-309
title: 'Cotas de memoria: OperationLog VecDeque, poda BudgetTracker y cap de cola OPFS'
status: In Progress
assignee: []
created_date: '2026-12-24T15:47:55Z'
updated_date: '2026-12-24T18:19:20Z'
labels:
  - audit-2026-12
  - performance
dependencies: []
references:
  - docs/audit-2026-12-security-perf.md
priority: low
ordinal: 309000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgos Bajos de cotas: OperationLog expulsa con remove(0) O(n) al llegar al cap y undo/redo devuelven el documento clonado entero (crates/editor-model/src/operation_log.rs:195,:218; ≥6 familias × 1000 entradas con payloads completos acotan solo por conteo); BudgetTracker.per_session nunca expulsa (crates/ai-proxy/src/session.rs:157; el cap de 4096 es del SessionStore, no del tracker); OPFS duplica bytes (espejo + cola) y la cola no tiene cota sin flush (editor-storage-web/src/opfs_core.rs:93,:463). VecDeque::pop_front, no devolver snapshot completo en undo/redo, podar la entrada del tracker al expirar/emitir sesión y cap de cola OPFS con error.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 OperationLog expulsa en O(1) y sus familias quedan acotadas también en bytes o con payloads compartidos declarados
- [ ] #2 BudgetTracker y la cola OPFS tienen poda/cap efectivos con test focal en verde
<!-- AC:END -->
