---
id: TASK-514
title: Vincular evidencia de Undo y gates al artefacto servido realmente
status: In Progress
assignee: []
created_date: '2026-12-26T18:06:52Z'
updated_date: '2026-12-26T19:22:27Z'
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
- [ ] #1 Ejecución verifica identidad del artefacto realmente cargado, no solo fichero local; discrepancia es FAIL/NOT_RUN según causa y no pasa inadvertida. Agrupar comprobación por cohorte/servidor, sin rehashear por cada test.
- [ ] #2 Descubrimiento no hace hash/log en colección, reporte JSON válido; conservar cinco casos y recibo de tiempos y aserciones.
- [ ] #3 Distinguir ejecución, skip y cobertura declarada en Full; probar versión servida distinta con fixture local, no modificar artefacto estable.
<!-- AC:END -->
