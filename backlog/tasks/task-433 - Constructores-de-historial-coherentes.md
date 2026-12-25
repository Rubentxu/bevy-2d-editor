---
id: TASK-433
title: Constructores de historial coherentes
status: Done
assignee: []
created_date: '2026-12-25T21:07:54Z'
updated_date: '2026-12-25T21:30:39Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:history
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: high
type: task
ordinal: 433000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Default de OperationLog tiene capacidad cero. Censar consumidores y hacer explícita la desactivación.
Reserva: history
Referencias: crates/editor-model/src/{bounded_history,operation_log}.rs
Antecedentes: TASK-344, TASK-405
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Caracterizar consumidores de Default y new
- [x] #2 Constructor normal conserva entradas y desactivación explícita si necesaria
- [x] #3 Pruebas de compatibilidad y límites
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: bounded_history 10/10 sobre 9a8c36e (worker: 112 focales y downstream check OK). Censo exhaustivo: cero consumidores de Default directo en logs publicos y cero necesidad legitima de capacidad cero; Default==new() en los tres logs, disabled() explicito como opt-in, nucleo sin Default. Sin consumidores rotos.
<!-- SECTION:FINAL_SUMMARY:END -->
