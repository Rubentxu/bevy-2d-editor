---
id: TASK-399
title: Selección proporcional de pruebas por capacidad
status: In Progress
assignee: []
created_date: '2026-12-25T11:01:15Z'
updated_date: '2026-12-25T12:14:36Z'
labels:
  - deuda-tecnica
  - consolidacion-r4
  - area:testing
  - clase:task
  - oleada:consolidacion-tecnica
dependencies:
  - TASK-390
priority: medium
type: task
ordinal: 399000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Extender inventario existente con impacto verificable, reutilizando Gallery como corpus y receipts válidos; sin scheduler nuevo.
Ámbito: tools/pipeline-inventory; pipelines/; gallery corpus
Referencias: TASK-183, TASK-244, TASK-272, TASK-334
Verificación: tests del selector y contratos afectados
Sucesora residual de TASK-183, TASK-244, TASK-272, TASK-334 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
Depende de la identidad fiable de evidencias (R1): reutiliza receipts.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cambio conocido selecciona checks afectados y cambio incierto escala al gate superior.
- [ ] #2 Casos negativos prueban que no se omiten contratos afectados; gates obligatorios intactos.
- [ ] #3 Comparar coste de una tarea representativa y registrar evidencia.
<!-- AC:END -->
