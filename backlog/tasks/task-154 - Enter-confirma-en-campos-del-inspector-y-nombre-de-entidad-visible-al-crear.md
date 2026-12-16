---
id: TASK-154
title: Enter confirma en campos del inspector (y nombre de entidad visible al crear)
status: In Progress
assignee: []
created_date: '2026-12-16T16:02:43Z'
updated_date: '2026-12-16T17:16:45Z'
labels:
  - ux
  - gui
  - inspector
dependencies: []
priority: low
ordinal: 154000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: informe SS5.7/SS5.8 (goldfish CORREGIR bajo): Enter en campos numericos/texto del Inspector no confirma el valor; y una entidad recien creada sin componentes es invisible en el lienzo sin marca que lo explique. Alcance minimo: Enter commitea el campo como lo hace blur; al crear entidad se senala su posicion o se marca 'sin componentes' en jerarquia/inspector hasta que tenga algo visible.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Enter en un campo del Inspector aplica el valor igual que salir del campo
- [ ] #2 La entidad recien creada es localizable (marca visual o texto 'sin componentes')
<!-- AC:END -->
