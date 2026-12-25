---
id: TASK-108
title: Endurecer patron (c) fill+submit sin verificar en specs dentro de CI
status: Done
assignee: []
created_date: '2026-12-14T22:20:30Z'
updated_date: '2026-12-25T09:19:21Z'
labels:
  - ux
  - gui
  - tests
  - area:frontend
  - clase:enhancement
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-99
priority: medium
type: enhancement
ordinal: 108000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 3(c): 33 parejas fill+click sin verificar valor/resultado en specs CI; concentrado en task96-tiles-gui (6), task98-layers-tile-row (3), task70 y task74 (2), mas singles en task59/66/67/73/75/78/89/94 y otros listados. Causa ya vista en TASK-94: re-render resetea el input controlado entre fill y click.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cero fill+click sin verificar en los archivos listados segun el grep del informe
- [x] #2 Valor y estado observable verificados tras cada submit (poll con reintento fill+submit donde aplique)
- [x] #3 Gates afectados en verde en dos ejecuciones consecutivas sobre la misma revision
<!-- AC:END -->

## Scope split oleada endurecimiento (2026-12-15)

Unico dueno por archivo. TASK-108 (este worker): patron (c) en task96-tiles-gui, task98-layers-tile-row, task70-visible-failure-feedback, task74-logic-roundtrip, task66-clip-markers, task75-tilesets, task78-addcomponent-defaults, task94-clip-rename; patron (d) en esos mismos archivos si el flujo usa dialogo; waitForTimeout de task70 (primer corte TASK-109, dueno aqui). El (c) unico de task59 lo cubre el corte TASK-109 (dueno del archivo); los de multi-scene y task28, TASK-107.

## Cierre (2026-12-15)

Patron (c) endurecido: fill+submit verifica valor y estado observable; el fix de producto impide re-clics mientras el submit esta en vuelo (dialogo de prompt). task96/task98 verdes en focal y en la corrida consolidada.

Evidencia de cierre: corrida PipelineK completa local SUCCESS sobre `ec6e5a2` (run `5e52c2b0-735a-41c5-9b5e-bc09deeb772e`, FULL_EXIT=0), que incluye las configs afectadas; verificacion focal previa por config sobre la misma revision consolidada. Integracion por cherry-pick desde la rama del worker/PR (sin GitHub Actions, norma TASK-121).
