---
id: TASK-406
title: Ampliar cohorte semántica pura con coste demostrado
status: Done
assignee: []
created_date: '2026-12-25T14:52:31Z'
updated_date: '2026-12-25T16:16:08Z'
labels:
  - deuda-tecnica
  - consolidacion-r5
  - area:rust
  - clase:task
  - oleada:deuda-r5
dependencies: []
priority: medium
type: task
ordinal: 406000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Migrar un grupo representativo de pruebas puras; no repetir piloto de agrupación Rust rechazado.
Reserva: RUST
Referencias: crates/editor-application/Cargo.toml, crates/editor-semantic-cohort
Antecedentes: TASK-392, TASK-395
Verificación: Cargo tree y cohorte pura; replay focal
Sucesora residual de TASK-392, TASK-395 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Grafo sin Bevy en cohorte pura; inventario y garantías preservados.
- [x] #2 Comparar wall time, enlace, memoria y disco; adoptar solo mejora neta.
- [x] #3 Perfil completo y replay mantienen paridad.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: cohorte 37 passed (8 targets) e inventario/huerfanos/budget exit 0 sobre 8e50568. 6 suites puras migradas con git mv (28 tests, sin duplicar); grafo 123 unicos 0 Bevy; frio del grupo 199,267s->~0 marginal en cohorte (55,413s total 9->37 tests) y relink 11,711s->1,411s: mejora neta adoptada. Replay focal por defecto en verde declarado por worker.
<!-- SECTION:FINAL_SUMMARY:END -->
