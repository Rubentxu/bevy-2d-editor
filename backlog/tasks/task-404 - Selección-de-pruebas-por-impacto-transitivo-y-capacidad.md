---
id: TASK-404
title: Selección de pruebas por impacto transitivo y capacidad
status: In Progress
assignee: []
created_date: '2026-12-25T14:52:17Z'
updated_date: '2026-12-25T15:25:52Z'
labels:
  - deuda-tecnica
  - consolidacion-r5
  - area:ci
  - clase:task
  - oleada:deuda-r5
dependencies: []
priority: high
type: task
ordinal: 404000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Usar cargo metadata y testigos existentes de capacidades y Gallery; no crear scheduler.
Reserva: CI
Referencias: tools/pipeline-inventory/selection.mjs
Antecedentes: TASK-399, TASK-244, TASK-272
Verificación: Tests selector, corpus Gallery, testigos afectados
Sucesora residual de TASK-399, TASK-244, TASK-272 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Dependencias transitivas y features relevantes cubiertas; incertidumbre escala.
- [ ] #2 Cambios GUI seleccionan testigo funcional cuando procede; gates obligatorios intactos.
- [ ] #3 Comparativa de coste y casos negativos; selector no certifica por sí mismo.
<!-- AC:END -->
