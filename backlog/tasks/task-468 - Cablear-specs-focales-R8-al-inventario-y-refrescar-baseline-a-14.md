---
id: TASK-468
title: Cablear specs focales R8 al inventario y refrescar baseline a 14
status: Done
assignee: []
created_date: '2026-12-26T02:34:55Z'
updated_date: '2026-12-26T03:14:28Z'
labels:
  - deuda-tecnica
  - consolidacion-r8
  - area:testing
  - clase:task
  - oleada:consolidacion-r8
dependencies: []
priority: high
type: task
ordinal: 468000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Derivada de cierre de TASK-466/467: la suite de inventario vuelve a fallar por (1) specs focales nuevas de la oleada R8 (459 logic-capability, 460 via controller/proofs, 463 revision-scalar es Rust, 465 reparent harness+real, 467 logic-binding-change, 452 platformer-jump, 450 layout-policy, 451 duplicate-key) en configs dedicados no referenciados por pipelines -> spec orphans; (2) rustIgnoredUnwired 14 > baseline 13 por el bench #[ignore] de TASK-463 en editor-bevy. Trabajo: cablear cada spec a su cohorte existente (patron TASK-449) sin engordar el Quick, refrescar baseline 13->14 con nota de metodo, y dejar trio inventory/orphans/budget + inventory.test.mjs en verde. Reserva: testing. Antecedentes: TASK-449 (misma derivada en R7), TASK-459..467, TASK-450..458.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 inventory/orphans/budget PASS sin huerfanas R8
- [x] #2 Baseline rustIgnoredUnwired refrescada a 14 con nota de metodo
- [x] #3 inventory.test.mjs en verde completo
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: trio inventory/orphans/budget PASS y inventory.test.mjs 49/49 sobre eb7e0e0 (antes 47/2). 14 specs focales R8 cableadas a cohortes domain/full existentes sin stages nuevos ni ejecucion duplicada; baseline rustIgnoredUnwired 13->14 con nota de metodo (bench deliberado TASK-463). Las 14 specs no se re-ejecutaron en navegador en esta tarea (listado + inventario estatico): declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
