---
id: TASK-425
title: Fuente única de metadatos de pruebas
status: Done
assignee: []
created_date: '2026-12-25T17:37:44Z'
updated_date: '2026-12-25T19:05:23Z'
labels:
  - deuda-tecnica
  - consolidacion-r6
  - area:ci
  - clase:task
  - oleada:consolidacion-r6
dependencies: []
priority: medium
type: task
ordinal: 425000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
reverseDependents textual coexiste con cargo metadata; targets se descubren por nombres. Censar consumidores y utilizar metadatos estructurados existentes; conservar fallback conservador.
Reconciliar por responsabilidad y AC con tablero/ramas activas; si equivalente ya verificado, omitir; si parcial, refinar por CLI sin reducir aceptación.
Reserva: Testing
Referencias: tools/pipeline-inventory/selection.mjs
Antecedentes: TASK-404, TASK-406
Verificación: Fixtures de metadata e inventario
Sucesora residual de TASK-404, TASK-406 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
Verificado al integrar: reverseDependents textual coexiste con cargo metadata en selection.mjs.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Retirar algoritmo anterior solo si no tiene consumidores necesarios.
- [x] #2 Targets, features y dependencias reflejan metadatos reales; casos desconocidos escalan.
- [x] #3 Comparar coste del selector y mantener gates obligatorios e inventario sin pérdidas.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: inventory.test 46/46 y trio inventory/orphans/budget PASS sobre b5e9459. reverseDependents retirado con evidencia de cero consumidores (solo comentarios historicos); targets/features/dependencias desde cargo metadata; fallback conservador extendido a bateria completa probado sin fugas focales. 8 planes reales byte-identicos; coste +~50ms en ramas test/gallery (peor caso CLI 133ms). Quick no ejecutado: el selector no toca su camino (solo contracts), declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
