---
id: TASK-433
title: Constructores de historial coherentes
status: In Progress
assignee: []
created_date: '2026-12-25T21:07:54Z'
updated_date: '2026-12-25T21:20:54Z'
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
- [ ] #1 Caracterizar consumidores de Default y new
- [ ] #2 Constructor normal conserva entradas y desactivación explícita si necesaria
- [ ] #3 Pruebas de compatibilidad y límites
<!-- AC:END -->
