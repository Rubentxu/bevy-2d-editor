---
id: TASK-551
title: Foco al cambiar de modo y Escape consistente en logica
status: In Progress
assignee: []
created_date: '2026-12-26T20:40:03Z'
updated_date: '2026-12-26T21:50:33Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 551000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoria UX (/tmp/ux-audit-2): el foco cae a <body> tras cada cambio de modo (escena/logica/codigo); Escape en logica con nodo no deselecciona; Welcome abre sin foco gestionado. El patron de restauracion existe en dialogos; falta en transiciones de modo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cada cambio de modo deja el foco en un destino sensato y anunciado por su nombre accesible
- [ ] #2 Escape en logica deselecciona el nodo como en escena (o se nombra la diferencia en ayuda)
<!-- AC:END -->
