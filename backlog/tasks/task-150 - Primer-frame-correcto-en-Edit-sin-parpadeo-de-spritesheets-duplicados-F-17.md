---
id: TASK-150
title: Primer frame correcto en Edit (sin parpadeo de spritesheets/duplicados F-17)
status: In Progress
assignee: []
created_date: '2026-12-16T16:02:07Z'
updated_date: '2026-12-16T18:35:06Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 150000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: F-17 del TASK-144 (spritesheets duplicadas en el primer frame de Edit). Revisar que el primer render tras cargar escena no pinte estado transitorio/duplicado. Criterio falsable: captura del primer frame tras Load == captura estable sin duplicados.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El primer frame tras cargar coincide con el estado estable (sin duplicados)
- [ ] #2 Spec de carga de escena en verde
<!-- AC:END -->
