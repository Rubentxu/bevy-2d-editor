---
id: TASK-432
title: Transiciones seguras de historiales
status: Done
assignee: []
created_date: '2026-12-25T21:07:45Z'
updated_date: '2026-12-25T21:20:52Z'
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
- [x] #1 Corregir ambos Redo y preservar cursor ante fallo
- [x] #2 Suite común de éxito, fallo, truncado y límites para los tres dominios
- [x] #3 Conservar errores públicos y comprobar atomicidad del applier por separado
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: task432 12/12 y operation_log (tres modulos) 96/96 sobre 3b8aad2. Bug real RED reproducido: redo de assets y logica avanzaba el cursor antes del apply y un fallo lo dejaba mintiendo; BoundedHistory gana transition_undo/redo (cursor solo tras exito) sin fusionar comandos; errores publicos preservados. Atomicidad del applier comprobada por separado en assets/logic (rutas representativas) y declarada NO garantizada por el log en OperationLog. Consumidores downstream no ejecutados en la tarea: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
