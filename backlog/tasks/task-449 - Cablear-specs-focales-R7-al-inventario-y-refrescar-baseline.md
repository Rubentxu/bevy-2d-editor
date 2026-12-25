---
id: TASK-449
title: Cablear specs focales R7 al inventario y refrescar baseline
status: Done
assignee: []
created_date: '2026-12-25T23:22:53Z'
updated_date: '2026-12-25T23:26:38Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:testing
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: high
type: task
ordinal: 449000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Derivada de la oleada R7 detectada al cerrar TASK-447: budget.mjs --check FAIL con (1) spec orphans: las specs focales de TASK-442..446 y TASK-448 viven en configs dedicados playwright.taskXXX.config.ts no referenciados por ningun pipeline (8 huerfanas); (2) rustIgnoredUnwired 13 > baseline 12 por el bench deliberado de TASK-436 (bench_sizing_and_counter_costs en bounded_history.rs). Trabajo: cablear cada spec a la cohorte/config que corresponda segun su tag y patron existente (domain/full, sin anadir suite completa al Quick), y refrescar la baseline 12->13 con nota de metodo en budget-baseline.json siguiendo el procedimiento TASK-291/383/407. Verificar trio inventory/orphans/budget en PASS e inventory.test.mjs en verde. Reserva: testing. Antecedentes: TASK-436, TASK-442..448.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 inventory/orphans/budget en PASS sin huerfanas R7
- [x] #2 Baseline rustIgnoredUnwired refrescada a 13 con nota de metodo
- [x] #3 Specs cableadas a cohorte existing sin engordar el Quick
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: inventory.test 46/46, budget PASS y orphans PASS sobre cd2daea+c1e14c0. Las 8 specs huerfanas (442-446, 448 y tambien 428/438) cableadas a cohortes existentes sin engordar el Quick; baseline rustIgnoredUnwired 12->13 con nota (bench TASK-436). Derivada corregida en followup: pin TASK-403 del perfil quick sincronizado con el proof anadido por TASK-428. Specs ejecutadas: verificado --list por cohorte en la tarea; suite domain completa NOT_RUN declarada.
<!-- SECTION:FINAL_SUMMARY:END -->
