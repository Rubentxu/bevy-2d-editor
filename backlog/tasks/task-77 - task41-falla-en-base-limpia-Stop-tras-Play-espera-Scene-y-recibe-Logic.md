---
id: TASK-77
title: 'task41 falla en base limpia: Stop tras Play espera Scene y recibe Logic'
status: In Progress
assignee: []
created_date: '2026-12-13T13:09:23Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 77000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo de TASK-74 con evidencia: el spec task41-canonical-game (config full) falla en la linea 277 tanto con el cambio de TASK-74 como sin el (verificado con stash sobre base limpia aadefdb, misma linea y mensaje): tras Play/Stop espera modo Scene y recibe Logic. Posible choque entre la expectativa del spec y la semantica de TASK-28 (volver al documento/modo previo). Es preexistente y no entra en la cohorte smoke; hay que decidir si manda el spec o el comportamiento y dejar la suite full en verde.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 task41-canonical-game pasa en la config full en flujo limpio
- [ ] #2 La semantica de retorno tras Stop queda documentada en el spec (Scene fijo o documento previo) y el comportamiento la cumple
<!-- AC:END -->
