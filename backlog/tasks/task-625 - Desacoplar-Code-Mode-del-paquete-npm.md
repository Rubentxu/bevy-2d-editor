---
id: TASK-625
title: Desacoplar Code Mode del paquete npm
status: To Do
assignee: []
created_date: '2026-12-27T20:17:34Z'
labels: []
dependencies:
  - TASK-620
priority: high
ordinal: 625000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
RS-04 · Separar plan de operaciones de programa arbitrario. El cliente de producto usa solo Rust. Retirar dependencia de bundles SDK en contratos y ejemplos.
proveedor autorizado, pruebas y catálogo
Una entrega aislada y verificación independiente antes de retirar el consumidor anterior.
Antecedentes TASK-177, TASK-189, TASK-195
R22 · consumidores.md y sustitucion.csv. Comparar resultados con la versión congelada.
Fuente: Bevy-2D-R22-Rust.zip (RS-04), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Sin proveedor el programa aislado queda no disponible, nunca se ejecuta en el host.
- [ ] #2 Probar operación permitida, rechazo, cancelación y límites con proveedor autorizado. Los lotes de datos sin código usan el servicio Rust con permisos equivalentes.
- [ ] #3 Una ejecución repetida de escritura no se duplica.
<!-- AC:END -->
