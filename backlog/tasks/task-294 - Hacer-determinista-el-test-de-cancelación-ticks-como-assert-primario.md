---
id: TASK-294
title: 'Hacer determinista el test de cancelación: ticks como assert primario'
status: Done
assignee: []
created_date: '2026-12-24T15:45:54Z'
updated_date: '2026-12-25T09:19:33Z'
labels:
  - audit-2026-12
  - testing
  - area:testing
  - clase:task
  - oleada:audit-2026-12
  - sin-hito
dependencies: []
references:
  - docs/audit-2026-12-testing.md
priority: medium
type: task
ordinal: 294000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo MEDIA H5: cancel_during_active_generation exige elapsed < 600ms cuando lo no cancelado tarda ~1000ms (margen ×1,67) bajo el slice bld con tope de CPU; un stall de scheduling >500ms lo pone rojo sin defecto (experiments.rs:1254-1285, sleeps fijos de 100/80/120ms). Ya existe patrón atenuante (wait_started por canal :1259 y assert estructural de ticks): dejar ticks<25 como assert primario determinista y degradar elapsed a medición no bloqueante o umbral <900ms; sondear el tick counter en vez de sleeps fijos.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El assert bloqueante del test es el conteo de ticks, no el tiempo de reloj
- [x] #2 El test pasa repetido (varias corridas focales) bajo carga sin ajustes de umbral por máquina
<!-- AC:END -->
