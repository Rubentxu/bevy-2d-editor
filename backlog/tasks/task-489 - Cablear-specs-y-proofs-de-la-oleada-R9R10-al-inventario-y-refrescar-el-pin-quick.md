---
id: TASK-489
title: >-
  Cablear specs y proofs de la oleada R9+R10 al inventario y refrescar el pin
  quick
status: Done
assignee: []
created_date: '2026-12-26T11:40:52Z'
updated_date: '2026-12-26T11:45:42Z'
labels:
  - deuda-tecnica
  - consolidacion-r9-r10
  - area:testing
  - clase:task
  - oleada:consolidacion-r9-r10
dependencies: []
priority: high
type: task
ordinal: 489000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Derivada de cierre de TASK-478/484/487 (patron TASK-449/468): al terminar la oleada quedan 6 specs huerfanas (task471-code-list-polling @domain, task483-logic-read-health, task484-undo-redo-real @domain, task485-logic-binding-domain, task486-duplicate-cardinality, task488-provisional-scene-identity) con sus playwright.taskNNN.config.ts fuera de pipeline, proofs Node nuevos sin registrar en el perfil quick que toca (code-file-list-controller de TASK-471 si falta pin, logic-binding-command de TASK-485 solo en --profile all, multiSelectProjection de TASK-474) y el pin de conteo de proofs del perfil quick desfasado (espera 4, hay 6: inventory.test caia por eso). Trabajo: cablear cada spec a su cohorte domain/full existente via la declaracion por proyecto de TASK-478/TASK-487 sin duplicar ejecuciones ni engordar Quick, registrar los proofs en sus perfiles correctos, refrescar el pin/baseline solo con lo que el conteo real justifique, y dejar trio inventory/orphans/budget + inventory.test.mjs (59+ tests) en verde completo. Reserva: testing. Antecedentes: TASK-449, TASK-468, TASK-478, TASK-487.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Trio inventory/orphans/budget PASS sin huerfanas de la oleada R9+R10
- [x] #2 Proofs Node de la oleada registrados en su perfil y pin quick refrescado con metodo
- [x] #3 inventory.test.mjs en verde completo
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: trio inventory/orphans/budget PASS y inventory.test.mjs 62/62 sobre fc5c18a. Las 6 specs de la oleada cableadas a domain/full via la declaracion por proyecto (239/239, cero huerfanas, sin duplicar ejecuciones); proofs multiSelectProjection y logic-binding-command registrados en quick con coste medido (+0,1 s); pin quick 4->8 y baseline refrescada con metodo. Las 6 specs no se ejecutaron en navegador en esta tarea (descubrimiento --list): declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
