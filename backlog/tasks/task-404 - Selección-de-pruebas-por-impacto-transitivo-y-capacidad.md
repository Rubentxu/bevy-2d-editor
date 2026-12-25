---
id: TASK-404
title: Selección de pruebas por impacto transitivo y capacidad
status: Done
assignee: []
created_date: '2026-12-25T14:52:17Z'
updated_date: '2026-12-25T15:34:20Z'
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
- [x] #1 Dependencias transitivas y features relevantes cubiertas; incertidumbre escala.
- [x] #2 Cambios GUI seleccionan testigo funcional cuando procede; gates obligatorios intactos.
- [x] #3 Comparativa de coste y casos negativos; selector no certifica por sí mismo.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tests 36/36 y probes propias sobre a088204 (editor-protocol -> focal 11 pasos con dependientes transitivos distancia 1-2 + testigos capacidad/Gallery; build.rs -> full). Impacto desde cargo metadata (no regex), features default/cross-crate con testigos namespaced; incierto escala sin fugas; pipelines intactos y selector no certifica (documentado).
<!-- SECTION:FINAL_SUMMARY:END -->
