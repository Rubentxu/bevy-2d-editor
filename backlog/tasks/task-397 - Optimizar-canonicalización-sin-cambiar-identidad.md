---
id: TASK-397
title: Optimizar canonicalización sin cambiar identidad
status: Done
assignee: []
created_date: '2026-12-25T11:00:58Z'
updated_date: '2026-12-25T12:53:47Z'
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
- [x] #1 Corpus de hashes idéntico, incluidos números y errores; no cambiar CAS ni formato.
- [x] #2 Benchmark representativo demuestra beneficio antes de adoptar; si no, conservar implementación.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: revision 10/10 sobre 1ddc68b. Decision ADOPTAR medida: streaming writer 1.27-1.93x y allocs Value -99.99% en harness reproducible (examples/task397_bench.rs + results); corpus 29/29 identico incl. numeros y sentinels de error. La alternativa to_value rechazada con evidencia: ensancha f32->f64 y rompe identidad (rig 5225ae04 vs 5ec840e0). Rama preserve_order no ejercitada: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
