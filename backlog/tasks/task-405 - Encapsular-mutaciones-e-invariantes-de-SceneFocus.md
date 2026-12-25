---
id: TASK-405
title: Encapsular mutaciones e invariantes de SceneFocus
status: In Progress
assignee: []
created_date: '2026-12-25T14:52:24Z'
updated_date: '2026-12-25T15:19:48Z'
labels:
  - deuda-tecnica
  - consolidacion-r5
  - area:session
  - clase:task
  - oleada:deuda-r5
dependencies: []
priority: high
type: task
ordinal: 405000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
DT-B/DT-03: caracterizar doc_mut/log_mut y take/set; migrar un flujo real a operación semántica con propietario explícito.
Reserva: SESSION
Referencias: crates/editor-model/src/scene_focus.rs, crates/editor-model/src/session_port.rs, crates/editor-application/src/session.rs
Antecedentes: TASK-393, TASK-401, TASK-282
Verificación: Tests modelo y session_domain_ports; integración focal
Sucesora residual de TASK-393, TASK-401, TASK-282 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Dirty, revisión e historial coherentes en éxito y fallo.
- [ ] #2 Accesos innecesarios retirados sin romper consumidores; aislamiento de sesiones probado.
- [ ] #3 No crear puertos paralelos ni mantener locks durante reentrada.
<!-- AC:END -->
