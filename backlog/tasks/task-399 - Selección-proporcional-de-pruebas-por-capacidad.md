---
id: TASK-399
title: Selección proporcional de pruebas por capacidad
status: Done
assignee: []
created_date: '2026-12-25T11:01:15Z'
updated_date: '2026-12-25T12:28:28Z'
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
- [x] #1 Cambio conocido selecciona checks afectados y cambio incierto escala al gate superior.
- [x] #2 Casos negativos prueban que no se omiten contratos afectados; gates obligatorios intactos.
- [x] #3 Comparar coste de una tarea representativa y registrar evidencia.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: inventory.test 22/22, budget PASS y selector probe: Gallery->focal, sin entradas->full sobre 8d55276. Impacto derivado de disco (Gallery, node proofs ejecutados, testigos --lib desde Cargo.toml); incierto escala a full sin fugas; receipts informan y nunca omiten pasos; pipelines/ sin cambios (gates intactos). Coste representativo registrado en pyramid.md (focal 0,593s tras churn 9,384s vs suelo versionado).
<!-- SECTION:FINAL_SUMMARY:END -->
