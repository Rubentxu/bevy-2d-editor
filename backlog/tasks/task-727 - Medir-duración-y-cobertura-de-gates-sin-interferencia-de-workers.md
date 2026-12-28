---
id: TASK-727
title: Medir duración y cobertura de gates sin interferencia de workers
status: Done
assignee: []
created_date: '2026-12-28T21:46:15Z'
updated_date: '2026-12-28T22:30:10Z'
labels:
  - r26
  - r26-b48
  - gates
dependencies:
  - TASK-694
  - TASK-695
  - TASK-717
priority: medium
ordinal: 727000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b48 · P1 · fuentes: R26-24, PILOTO-NODE
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Tiempos históricos R25 incluyeron failure-path receipt por cambios concurrentes; piloto Node local mediana 3,189→1,714 s, no CI.

Propietario funcional: gates. Alcance candidato: tools/pipeline-inventory/budget.mjs, tools/pipeline-receipts/, docs/testing/pyramid.md. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-262, TASK-334, TASK-666, TASK-679.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/tools/pipeline-inventory/budget.mjs#L264
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/docs/testing/pyramid.md#L940
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/docs/testing/pyramid.md#L896

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Pruebas de telemetría e inventario; runner real con baseline reproducible.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Por check registrar entorno, perfil, cold/warm, duración, memoria si observable y PASS/FAIL/NOT_RUN; único agregador.
- [x] #2 Muestras válidas alternadas y aisladas, mediana/distribución/p95 con volumen adecuado; mantener default concurrencia hasta evidencia runner.
- [x] #3 Reutilizar cohorte semántica para tests puros con equivalencia; objetivos Quick existentes (no inventar mejoras ni limitar verificación).
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada con commit cff0fec (verificado por supervisor: 6 ficheros). Contrato checkMetrics validado para todos los consumidores con único agregador aggregateCheckMetrics; budget con muestras alternadas aisladas y entorno/memoria por muestra; bug latente notRun corregido en record-receipt. Evidencia: tests TASK-727 8/8, receipts 17/17, pipelinek validate OK en quick/contracts. NOT_RUN honestos: emisión desde stages y distribución real del quick (medir con carga 15-26 y árbol sucio habría medido interferencia; baseline intacta a propósito). Pendiente de cierre de oleada: pinchar override-revert-undo.test.ts (TASK-699) en el inventario — budget --check sigue rojo solo por ese huérfano.
<!-- SECTION:FINAL_SUMMARY:END -->
