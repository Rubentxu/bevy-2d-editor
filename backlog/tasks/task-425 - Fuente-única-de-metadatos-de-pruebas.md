---
id: TASK-425
title: Fuente única de metadatos de pruebas
status: In Progress
assignee: []
created_date: '2026-12-25T17:37:44Z'
updated_date: '2026-12-25T19:01:54Z'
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
- [ ] #1 Retirar algoritmo anterior solo si no tiene consumidores necesarios.
- [ ] #2 Targets, features y dependencias reflejan metadatos reales; casos desconocidos escalan.
- [ ] #3 Comparar coste del selector y mantener gates obligatorios e inventario sin pérdidas.
<!-- AC:END -->
