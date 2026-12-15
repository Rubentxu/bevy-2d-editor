---
id: TASK-114
title: Escape desde el Inspector devuelve el foco al invocador (residuo TASK-97)
status: In Progress
assignee: []
created_date: '2026-12-14T22:21:09Z'
labels:
  - ux
  - gui
dependencies:
  - TASK-99
priority: medium
ordinal: 114000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Residuo declarado de TASK-97 (anotado en su spec): Escape desde el Inspector sigue perdiendo el foco a BODY, forzando a usuario de teclado a renavegar desde el principio. Preexistente, fuera del alcance de aquella tarea.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Escape desde un campo del Inspector restaura el foco a un elemento invocador observable (nunca BODY)
- [ ] #2 Gate nuevo o extension del de TASK-97 en verde en dos ejecuciones consecutivas
- [ ] #3 Sin regresion en foco de TASK-42 ni en task97
<!-- AC:END -->


## Estado (2026-12-15)

Worker asignado en worktree aislado (Escape desde el Inspector: foco nunca a BODY).
