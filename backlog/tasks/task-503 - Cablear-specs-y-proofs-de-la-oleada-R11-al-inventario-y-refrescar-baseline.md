---
id: TASK-503
title: Cablear specs y proofs de la oleada R11 al inventario y refrescar baseline
status: Done
assignee: []
created_date: '2026-12-26T15:24:39Z'
updated_date: '2026-12-26T15:30:04Z'
labels:
  - deuda-tecnica
  - consolidacion-r11
  - area:testing
  - clase:task
  - oleada:consolidacion-r11
dependencies: []
priority: high
type: task
ordinal: 503000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Derivada de cierre de TASK-484/489/502 (patron TASK-449/468/489): al terminar R11 quedan 3 specs huerfanas (task492-last-edit-intent @domain, task493-first-save-identity, task496-selection-intent), 2 node huerfanas (code-file-intent de TASK-492 y scene-list-reconciliation de TASK-493, descubiertas solo con --profile all), configs playwright.task{492,493,496} fuera de pipeline y rustIgnoredUnwired 15 > baseline 14 por el bench deliberado #[ignore] de TASK-497. Trabajo: cablear cada spec a su cohorte domain/full via la declaracion por proyecto de TASK-478 sin duplicar ejecuciones ni engordar Quick, registrar los proofs en su perfil correcto midiendo coste, refrescar baseline 14->15 con nota de metodo (bench TASK-497), y dejar trio inventory/orphans/budget + inventory.test.mjs en verde completo. Reserva: testing. Antecedentes: TASK-478, TASK-487, TASK-489, TASK-500, TASK-501.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Trio inventory/orphans/budget PASS sin huerfanas de la oleada R11
- [x] #2 Baseline rustIgnoredUnwired refrescada a 15 con nota de metodo
- [x] #3 inventory.test.mjs en verde completo
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: trio PASS e inventory.test.mjs 74/74 sobre 8d7a2a6. Las 3 specs de la oleada cableadas a domain/full, proofs code-file-intent y scene-list-reconciliation en quick, baseline rustIgnoredUnwired 14->15 con nota del bench TASK-497. Ejecucion en navegador de las cableadas no revalidada aqui (solo descubrimiento/inventario): declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
