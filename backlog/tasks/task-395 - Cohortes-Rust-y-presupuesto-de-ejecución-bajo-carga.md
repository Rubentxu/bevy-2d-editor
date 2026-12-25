---
id: TASK-395
title: Cohortes Rust y presupuesto de ejecución bajo carga
status: In Progress
assignee: []
created_date: '2026-12-25T11:00:43Z'
updated_date: '2026-12-25T11:54:10Z'
labels:
  - deuda-tecnica
  - consolidacion-r4
  - area:testing
  - clase:task
  - oleada:consolidacion-tecnica
dependencies: []
priority: high
type: task
ordinal: 395000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Agrupar un conjunto representativo de targets pesados y medir enlazado; preservar workers:4 de Playwright y reutilizar bld/PipelineK.
Ámbito: crates/editor-bevy/tests; tools/pipeline-inventory; pipelines/
Referencias: TASK-334, TASK-335, TASK-388
Verificación: cohorte piloto, inventario, benchmark comparable
Sucesora residual de TASK-334, TASK-335, TASK-388 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Inventario antes/después equivalente, sin perder aislamiento necesario.
- [ ] #2 Medir wall time, enlace, disco y memoria en condiciones comparables; adoptar solo mejora demostrada.
- [ ] #3 Quick caliente ≤15s y frío ≤60s como objetivos existentes; registrar éxito real o NOT_RUN, sin confundir etapas con gate.
<!-- AC:END -->
