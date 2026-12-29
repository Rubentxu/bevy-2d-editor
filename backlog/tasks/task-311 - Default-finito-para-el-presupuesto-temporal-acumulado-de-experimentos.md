---
id: TASK-311
title: Default finito para el presupuesto temporal acumulado de experimentos
status: Done
assignee: []
created_date: '2026-12-24T15:48:11Z'
updated_date: '2026-12-25T09:19:39Z'
labels:
  - audit-2026-12
  - performance
  - area:rust
  - clase:task
  - oleada:audit-2026-12
  - sin-hito
dependencies: []
references:
  - docs/audit-2026-12-security-perf.md
priority: low
type: task
ordinal: 311000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Bajo: el presupuesto temporal acumulado de experimentos está desactivado por defecto (0 = ilimitado, crates/editor-application/src/experiments.rs:195 y :1375) pese a existir el mecanismo desde TASK-266. Dar un default finito a max_accumulated_run_ms (conservando 0 como opt-out explícito documentado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Toda sesión nueva hereda un presupuesto temporal acumulado finito; 0 sigue significando ilimitado solo si se pide expresamente
- [x] #2 El test de tiempo acumulado de experiments pasa con el nuevo default
<!-- AC:END -->
