---
id: TASK-679
title: Concurrencia configurable (1-2) en node-proofs del inventario
status: To Do
assignee: []
created_date: '2026-12-28T12:41:00Z'
labels:
  - inventario
  - r25
  - r25-09
dependencies: []
priority: medium
ordinal: 679000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-09 · tools/pipeline-inventory/node-proofs.mjs:156-162 serializa procesos independientes. Probar concurrencia configurable 1 o 2, por defecto conservador; el piloto R25 midió ~40 % de ahorro en el tramo quick (mediciones no extrapolables).
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Concurrencia configurable 1 o 2 con valor por defecto conservador: un proceso por fichero, orden de informe estable y limpieza al fallar.
- [ ] #2 La salida no nula se propaga; se comparan muestras alternas en CI y se vuelve a 1 si hay interferencias.
<!-- AC:END -->
