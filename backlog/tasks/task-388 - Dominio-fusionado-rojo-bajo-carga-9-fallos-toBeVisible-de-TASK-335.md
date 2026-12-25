---
id: TASK-388
title: 'Dominio fusionado rojo bajo carga: 9 fallos toBeVisible de TASK-335'
status: In Progress
assignee: []
created_date: '2026-12-25T08:55:06Z'
updated_date: '2026-12-25T09:37:23Z'
labels:
  - testing
  - area:testing
  - clase:task
  - oleada:audit-2026-12
milestone: m-12
dependencies: []
priority: medium
type: task
ordinal: 388000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Residual declarado por TASK-335 al consolidar a una invocacion por cohorte: la corrida domain fusionada dio 228 passed / 9 failed (runtime-preview-v2 x7, hierarchy-badges, entity-drag-drop; todos toBeVisible) con la maquina a load 13-33, mientras los mismos specs pasaban en solitario en las lineas anteriores 10 minutos antes. Hay que determinar si es sensibilidad a carga preexistente o efecto del cambio de perfil de paralelismo (workers por proyecto en la config domain fusionada frente a las lineas viejas) y dejar el dominio verde en corrida completa en condiciones de gate, ajustando workers/timeouts de espera por senal si la causa es contencion, sin relajar aserciones ni reintroducir waitForTimeout (TASK-332).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cohorte domain completa en verde en una corrida con la config fusionada
- [ ] #2 Si la causa es contencion, el ajuste queda en la config con su medicion; si es flaky preexistente, queda registrado con su evidencia
<!-- AC:END -->
