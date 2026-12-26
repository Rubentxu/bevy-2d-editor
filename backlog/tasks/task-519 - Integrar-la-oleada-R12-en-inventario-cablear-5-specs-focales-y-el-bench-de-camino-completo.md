---
id: TASK-519
title: >-
  Integrar la oleada R12 en inventario: cablear 5 specs focales y el bench de
  camino completo
status: In Progress
assignee: []
created_date: '2026-12-26T19:55:09Z'
updated_date: '2026-12-26T19:55:24Z'
labels:
  - agent-first
  - r12
  - testing
dependencies: []
priority: high
ordinal: 519000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
No ejecutes el FULL: integra los artefactos de verificacion de la oleada R12 (TASK-504..518) en el inventario/pipeline oficial. Medido tras cerrar la oleada: 5 specs huerfanas (task504-save-receipt, task505-custody-real, task510-code-leave-gate, task512-selection-history, task518-stay-on-active-click) y rustIgnoredUnwired 16 > baseline 15 (bench task515_full_path_bench). Cablear cada spec a su config+pipeline (mismo patron que TASK-503/489: declarations, referencias en scripts/pipelines, pines de gates si la politica los exige), cablear o justificar el bench segun el patron #[ignore] de TASK-497, refrescar baseline solo con conteos medidos, y re-aislar cualquier regresion que el cableado destape (no debilitar asserts). Trinity objetivo: inventory/orphans/budget en verde con specsTotal actualizado y 0 huerfanas.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 inventory.mjs/orphans.mjs/budget.mjs en verde: 0 specs huerfanas de la oleada R12
- [ ] #2 rustIgnoredUnwired en baseline justificado (bench 515 cableado o baseline refrescado con conteo medido)
- [ ] #3 Specs cableadas ejecutan en su gate declarado (quick/contracts/full segun politica) sin debilitar asserts
<!-- AC:END -->
