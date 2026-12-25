---
id: TASK-405
title: Encapsular mutaciones e invariantes de SceneFocus
status: Done
assignee: []
created_date: '2026-12-25T14:52:24Z'
updated_date: '2026-12-25T15:25:51Z'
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
- [x] #1 Dirty, revisión e historial coherentes en éxito y fallo.
- [x] #2 Accesos innecesarios retirados sin romper consumidores; aislamiento de sesiones probado.
- [x] #3 No crear puertos paralelos ni mantener locks durante reentrada.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: scene_focus 17/17 y session_domain_ports 6/6 sobre 28b2cc7. Flujo kernel migrado a apply_recorded (SceneFocus posee registro/dirty/revision; fallo no toca log/dirty/revision); log_mut y with_log_mut retirados sin consumidores. doc_mut/take permanecen con consumidores vivos declarados (preview clips, playground wasm, swap). Sin puertos nuevos ni locks en reentrada.
<!-- SECTION:FINAL_SUMMARY:END -->
