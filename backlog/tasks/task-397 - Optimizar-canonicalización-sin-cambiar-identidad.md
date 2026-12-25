---
id: TASK-397
title: Optimizar canonicalización sin cambiar identidad
status: In Progress
assignee: []
created_date: '2026-12-25T11:00:58Z'
updated_date: '2026-12-25T12:42:44Z'
labels:
  - deuda-tecnica
  - consolidacion-r4
  - delivery:optional-optimization
  - area:model
  - clase:task
  - oleada:consolidacion-tecnica
dependencies: []
priority: low
type: task
ordinal: 397000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evaluar to_value y canonicalización consumidora frente a doble serialización y clones. Optimización opcional.
Ámbito: crates/editor-model/src/revision.rs
Referencias: TASK-285, TASK-337
Verificación: tests revision y benchmark
Sucesora residual de TASK-285, TASK-337 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Corpus de hashes idéntico, incluidos números y errores; no cambiar CAS ni formato.
- [ ] #2 Benchmark representativo demuestra beneficio antes de adoptar; si no, conservar implementación.
<!-- AC:END -->
