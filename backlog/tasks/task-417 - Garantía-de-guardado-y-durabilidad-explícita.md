---
id: TASK-417
title: Garantía de guardado y durabilidad explícita
status: In Progress
assignee: []
created_date: '2026-12-25T14:54:00Z'
updated_date: '2026-12-25T16:34:41Z'
labels:
  - deuda-tecnica
  - consolidacion-r5
  - area:store
  - clase:task
  - oleada:deuda-r5
dependencies: []
priority: medium
type: task
ordinal: 417000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Distinguir atomicidad de durabilidad; caracterizar promesa de guardado y coste de sincronización.
Reserva: STORE
Referencias: crates/editor-application/src/adapters/filesystem.rs
Antecedentes: TASK-191, TASK-357
Verificación: Integración focal de persistencia y benchmark
Sucesora residual de TASK-191, TASK-357 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Contrato de guardado explícito y coherente con UI.
- [ ] #2 Si exige durabilidad, implementar y verificar sincronización en puntos de guardado; si no, documentar decisión fundada.
- [ ] #3 CAS, atomicidad y latencia medidos; no sincronizar cada frame.
<!-- AC:END -->
