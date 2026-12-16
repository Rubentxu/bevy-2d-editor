---
id: TASK-157
title: Arrastrar entidades en Edit sobre el lienzo (picking)
status: In Progress
assignee: []
created_date: '2026-12-16T16:03:01Z'
updated_date: '2026-12-16T17:30:53Z'
labels:
  - ux
  - gui
  - canvas
dependencies: []
priority: medium
ordinal: 157000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: SS5.11 (goldfish CORREGIR, confirmado por codigo: no existe picking en Edit). Hoy mover una entidad exige teclear translation en el Inspector (~35-40s/entidad, F-04). Alcance: arrastrar el sprite selecciona y mueve la entidad actualizando Transform2D en vivo; soltar commitea una sola operacion de undo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Arrastrar una entidad en el lienzo la mueve y el Inspector refleja la nueva posicion
- [ ] #2 Un drag = una operacion de undo
- [ ] #3 Specs de canvas/inspector en verde
<!-- AC:END -->
