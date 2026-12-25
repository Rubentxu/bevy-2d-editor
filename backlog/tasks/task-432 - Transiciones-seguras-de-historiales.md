---
id: TASK-432
title: Transiciones seguras de historiales
status: In Progress
assignee: []
created_date: '2026-12-25T21:07:45Z'
updated_date: '2026-12-25T21:14:31Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:history
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: high
type: task
ordinal: 432000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Redo de assets y lógica avanza el cursor antes del éxito. Profundizar BoundedHistory sin fusionar comandos.
Reserva: history
Referencias: crates/editor-model/src/{bounded_history,operation_log,asset_operation_log,logic_operation_log}.rs
Antecedentes: TASK-344, TASK-409, TASK-410
Verificado al integrar: redo existe en asset_operation_log.rs y logic_operation_log.rs ademas del OperationLog principal.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Corregir ambos Redo y preservar cursor ante fallo
- [ ] #2 Suite común de éxito, fallo, truncado y límites para los tres dominios
- [ ] #3 Conservar errores públicos y comprobar atomicidad del applier por separado
<!-- AC:END -->
