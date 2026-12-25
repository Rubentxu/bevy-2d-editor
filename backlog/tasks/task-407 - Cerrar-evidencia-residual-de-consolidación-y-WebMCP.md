---
id: TASK-407
title: Cerrar evidencia residual de consolidación y WebMCP
status: In Progress
assignee: []
created_date: '2026-12-25T14:52:39Z'
updated_date: '2026-12-25T17:20:18Z'
labels:
  - deuda-tecnica
  - consolidacion-r5
  - area:ci
  - clase:task
  - oleada:deuda-r5
dependencies: []
priority: high
type: task
ordinal: 407000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Reconciliar evidencias existentes y ejecutar solo garantías pendientes sobre revisión exacta.
Reserva: CI
Referencias: pipelines/, frontend/
Antecedentes: TASK-334, TASK-390, TASK-395, TASK-396, TASK-400
Verificación: Supervisor: gates exigidos y aceptación independiente cuando proceda
Sucesora residual de TASK-334, TASK-390, TASK-395, TASK-396, TASK-400 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 WebMCP real con navegador fijado o bloqueo explícito sin PASS.
- [ ] #2 Quick frío y caliente medidos; contratos y full afectados ejecutados según política; release solo si exigido.
- [ ] #3 AC pendientes históricos reconciliados sin cambiar aceptación ni marcar NOT_RUN como PASS.
<!-- AC:END -->
