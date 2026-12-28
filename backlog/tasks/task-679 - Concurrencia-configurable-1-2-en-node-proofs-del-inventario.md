---
id: TASK-679
title: Concurrencia configurable (1-2) en node-proofs del inventario
status: Done
assignee: []
created_date: '2026-12-28T12:41:00Z'
updated_date: '2026-12-28T13:07:18Z'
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
- [x] #1 Concurrencia configurable 1 o 2 con valor por defecto conservador: un proceso por fichero, orden de informe estable y limpieza al fallar.
- [x] #2 La salida no nula se propaga; se comparan muestras alternas en CI y se vuelve a 1 si hay interferencias.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Concurrencia configurable 1|2 (flag --concurrency / env NODE_PROOFS_CONCURRENCY), defecto 1 secuencial intacto; con 2: pool acotado, salida capturada en orden de perfil, sin lanzar tras fallo y limpieza en finally. Evidencia: fixture del worker 23/23 (orden estable, exit propagado, limpieza) y muestras alternas c1 ~5.3s vs c2 ~4.3s bajo carga 24 sin interferencias; el supervisor reverificó quick exit 0 y concurrencia inválida exit 1 con causa. El defecto se mantiene en 1 por medición no concluyente bajo carga. Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
