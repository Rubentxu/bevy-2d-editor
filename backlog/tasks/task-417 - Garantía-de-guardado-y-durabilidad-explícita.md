---
id: TASK-417
title: Garantía de guardado y durabilidad explícita
status: Done
assignee: []
created_date: '2026-12-25T14:54:00Z'
updated_date: '2026-12-25T16:40:09Z'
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
- [x] #1 Contrato de guardado explícito y coherente con UI.
- [x] #2 Si exige durabilidad, implementar y verificar sincronización en puntos de guardado; si no, documentar decisión fundada.
- [x] #3 CAS, atomicidad y latencia medidos; no sincronizar cada frame.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: filesystem 10/10 y concurrent_writers 5/5 sobre f4c141f. Antes save atomico era write+rename sin sync (Ok no durable; rename podia commitear nombre nuevo con datos sin flush). Ahora sync_all de shadow antes del rename y de directorio despues, solo en ruta atomica/CAS, nunca por frame; 3 call-sites atomic=false pasan a true; contrato Durability explicito en el puerto. Coste medido +3,8..4,6ms/save. Supervivencia real a power-loss NOT_RUN inherente: declarado con residuales (dirs intermedios, Windows).
<!-- SECTION:FINAL_SUMMARY:END -->
