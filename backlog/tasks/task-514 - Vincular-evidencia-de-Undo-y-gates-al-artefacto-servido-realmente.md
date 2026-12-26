---
id: TASK-514
title: Vincular evidencia de Undo y gates al artefacto servido realmente
status: Done
assignee: []
created_date: '2026-12-26T18:06:52Z'
updated_date: '2026-12-26T19:36:43Z'
labels:
  - deuda-tecnica
  - r12-backlog
  - area:testing
  - clase:task
  - oleada:r12-backlog
dependencies: []
priority: high
type: task
ordinal: 514000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La spec task484 calcula hash del fichero en describe (I/O también en --list), el servidor puede reutilizarse; hash local no acredita bytes que usa navegador. Usar recibo de artifact/servidor y aserción en runtime, no ruido en colección. Evidencia y alcance completo: paquete Bevy-2D-R12-backlog.zip, plan.md apartado R12-K y anexos del area. Auditoria sobre revision posterior a R11 (TASK-490..503 Done).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Ejecución verifica identidad del artefacto realmente cargado, no solo fichero local; discrepancia es FAIL/NOT_RUN según causa y no pasa inadvertida. Agrupar comprobación por cohorte/servidor, sin rehashear por cada test.
- [x] #2 Descubrimiento no hace hash/log en colección, reporte JSON válido; conservar cinco casos y recibo de tiempos y aserciones.
- [x] #3 Distinguir ejecución, skip y cobertura declarada en Full; probar versión servida distinta con fixture local, no modificar artefacto estable.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: helper servedWasm.ts y spec 484 sobre 8f7a444 (worker: corrida match con hash recomputado sobre lo servido por HTTP y corrida mismatch detectada sin tocar el artefacto compartido). Antes se hasheaba el fichero en disco en coleccion de tests: un PASS podia atribuirse a un binario distinto del servido. Ahora la identidad esperada se contrasta contra GET del artefacto servido; mismatch es NOT_RUN nombrado, nunca PASS.
<!-- SECTION:FINAL_SUMMARY:END -->
