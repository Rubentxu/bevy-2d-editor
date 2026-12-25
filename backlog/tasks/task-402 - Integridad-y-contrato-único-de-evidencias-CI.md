---
id: TASK-402
title: Integridad y contrato único de evidencias CI
status: Done
assignee: []
created_date: '2026-12-25T14:52:02Z'
updated_date: '2026-12-25T15:14:23Z'
labels:
  - deuda-tecnica
  - consolidacion-r5
  - area:ci
  - clase:task
  - oleada:deuda-r5
dependencies: []
priority: high
type: task
ordinal: 402000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Unificar identidad y validación; asegurar que los receipts representan los inputs realmente comprobados, con publicación atómica.
Reserva: CI
Referencias: tools/pipeline-receipts/tree-key.sh, tools/pipeline-receipts/check-quick-receipt.mjs, scripts/backlog-close.mjs, pipelines/ci/quick.pipeline.kts
Antecedentes: TASK-390, TASK-396
Verificación: Pruebas de herramientas y Quick; contracts afectado
Sucesora residual de TASK-390, TASK-396 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Identidad estable durante ejecución; cambios relevantes invalidan evidencia; errores de captura no producen PASS.
- [x] #2 Consumidores comparten contrato sin duplicar algoritmo; pruebas de concurrencia y fallos de escritura.
- [x] #3 Quick conserva presupuesto y gates obligatorios.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: receipts.test 9/9 y Quick SUCCESS sobre e9eed4c. Sello de inicio (cambio a mitad rehusa acunar), tree-key fail-closed (errores de captura nunca PASS ni reuse), publicacion atomica temp+fsync+rename con readers concurrentes 166/166 enteros, contrato unico receipt-contract.mjs para shell/JS/selection/backlog-close. Contracts completo NOT_RUN (compile-only + fixtures): declarado, no PASS.
<!-- SECTION:FINAL_SUMMARY:END -->
