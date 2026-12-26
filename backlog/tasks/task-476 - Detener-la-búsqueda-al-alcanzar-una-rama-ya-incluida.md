---
id: TASK-476
title: Detener la búsqueda al alcanzar una rama ya incluida
status: Done
assignee: []
created_date: '2026-12-26T09:49:52Z'
updated_date: '2026-12-26T10:19:02Z'
labels:
  - deuda-tecnica
  - r9-mantenibilidad
  - area:frontend
  - clase:task
  - oleada:r9-mantenibilidad
dependencies: []
priority: medium
type: task
ordinal: 476000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R9-H · TASK-29, TASK-36. hierarchy-index.ts. Usar busqueda.patch como candidato medido. No introducir cachés globales. Evidencia y alcance completo: paquete Bevy-2D-R9-mantenibilidad.zip, plan.md apartado H y anexos del area.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Igualar resultados, orden de filas y de identificadores en casos con ciclos, duplicados, ausencias y búsqueda vacía
- [x] #2 Como máximo una consulta a parentById por identificador distinto en cadenas y estrellas de 2000 elementos con coincidencia total
- [x] #3 Probar filtrado, limpieza y selección en árbol virtualizado. Medir interacción antes de anunciar mejora en milisegundos
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 4fff885 (worker: corpus 520 casos identico al oraculo, conteo 2.001.000->2.000 lecturas en cadena de 2000, interaccion 281->74 ms mediana incluyendo render). Parche R9 adoptado tal cual tras git apply --check; sin caches globales, el conjunto de corte es el propio resultado ancestor-closed. Spec TASK-36 de 10k y busqueda en app completa no reejecutadas: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
