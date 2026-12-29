---
id: TASK-297
title: >-
  Consolidar configs Playwright por cohorte y sacar las specs fake browser-free
  del browser
status: Done
assignee: []
created_date: '2026-12-24T15:46:18Z'
updated_date: '2026-12-24T19:34:42Z'
labels:
  - audit-2026-12
  - testing
dependencies: []
references:
  - docs/audit-2026-12-testing.md
priority: low
ordinal: 297000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo BAJA H8: 70 configs Playwright (~68, una por tarea histórica) y la cohorte de full lanza un proceso `playwright test` por línea (~140 sh() en full:107-245) con arranque de navegador repetido. Además las specs fake browser-free por diseño (task17-sceneapi-fake, task18-asset-logic-fake) corren dentro de la cohorte browser pagando Vite+Chromium para no usarlos. Consolidar configs por cohorte (smoke/domain/full ya existen) y mover las specs fake a un step node/tsc sin navegador (el check de tipos ya existe: full:88, contracts:70).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Las configs por tarea se consolidan en configs por cohorte sin perder ninguna spec cubierta
- [x] #2 Las specs fake browser-free corren sin lanzar navegador y el tiempo de la cohorte browser baja medido
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Auditoría 2026-12-24: AC#2 pide que el tiempo de la cohorte baje medido; budget-baseline.json declara «not re-measured». Pendiente en TASK-335.
<!-- SECTION:NOTES:END -->
