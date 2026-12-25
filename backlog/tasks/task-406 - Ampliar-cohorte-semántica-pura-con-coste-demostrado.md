---
id: TASK-406
title: Ampliar cohorte semántica pura con coste demostrado
status: In Progress
assignee: []
created_date: '2026-12-25T14:52:31Z'
updated_date: '2026-12-25T16:07:13Z'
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
- [ ] #1 Grafo sin Bevy en cohorte pura; inventario y garantías preservados.
- [ ] #2 Comparar wall time, enlace, memoria y disco; adoptar solo mejora neta.
- [ ] #3 Perfil completo y replay mantienen paridad.
<!-- AC:END -->
