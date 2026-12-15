---
id: TASK-108
title: Endurecer patron (c) fill+submit sin verificar en specs dentro de CI
status: In Progress
assignee: []
created_date: '2026-12-14T22:20:30Z'
labels:
  - ux
  - gui
  - tests
dependencies:
  - TASK-99
priority: medium
ordinal: 108000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 3(c): 33 parejas fill+click sin verificar valor/resultado en specs CI; concentrado en task96-tiles-gui (6), task98-layers-tile-row (3), task70 y task74 (2), mas singles en task59/66/67/73/75/78/89/94 y otros listados. Causa ya vista en TASK-94: re-render resetea el input controlado entre fill y click.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cero fill+click sin verificar en los archivos listados segun el grep del informe
- [ ] #2 Valor y estado observable verificados tras cada submit (poll con reintento fill+submit donde aplique)
- [ ] #3 Gates afectados en verde en dos ejecuciones consecutivas sobre la misma revision
<!-- AC:END -->

## Scope split oleada endurecimiento (2026-12-15)

Unico dueno por archivo. TASK-108 (este worker): patron (c) en task96-tiles-gui, task98-layers-tile-row, task70-visible-failure-feedback, task74-logic-roundtrip, task66-clip-markers, task75-tilesets, task78-addcomponent-defaults, task94-clip-rename; patron (d) en esos mismos archivos si el flujo usa dialogo; waitForTimeout de task70 (primer corte TASK-109, dueno aqui). El (c) unico de task59 lo cubre el corte TASK-109 (dueno del archivo); los de multi-scene y task28, TASK-107.
