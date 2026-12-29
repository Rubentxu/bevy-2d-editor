---
id: TASK-275
title: Cablear task269-playground.spec.ts al pipeline y restaurar el quick gate
status: Done
assignee: []
created_date: '2026-12-24T15:42:21Z'
updated_date: '2026-12-25T09:19:33Z'
labels:
  - audit-2026-12
  - testing
  - area:testing
  - clase:task
  - oleada:audit-2026-12
  - sin-hito
dependencies: []
references:
  - docs/agent-first-cc-acceptance.md
priority: high
type: task
ordinal: 275000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Defecto D-CC1 de la aceptación TASK-274: task269-playground.spec.ts (+config) nunca se cableó a ningún pipeline (git grep task269 HEAD -- pipelines/ vacío). budget.mjs --check EXIT 1, r13 aborta en orphans y el quick gate muere en su primer stage (5 s caliente, 1 s frío), por lo que el benchmark frío/caliente contra el baseline de TASK-262 no es medible. Cablear el spec a la ruta de pipelines que corresponda (reutilizando la infraestructura existente, sin duplicar CI) o excluirlo explícitamente del inventario de orphans si su lane ya no aplica, con la decisión registrada.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 budget.mjs --check sale con exit 0 y sin huérfanos nuevos en tools/pipeline-inventory
- [x] #2 El quick gate de pipelines/ci/quick.pipeline.kts supera su primer stage y el benchmark frío/caliente contra TASK-262 es medible y queda registrado
<!-- AC:END -->
