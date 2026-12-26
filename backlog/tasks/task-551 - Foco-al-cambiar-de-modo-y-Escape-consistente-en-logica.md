---
id: TASK-551
title: Foco al cambiar de modo y Escape consistente en logica
status: Done
assignee: []
created_date: '2026-12-26T20:40:03Z'
updated_date: '2026-12-26T22:03:14Z'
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
- [x] #1 Cada cambio de modo deja el foco en un destino sensato y anunciado por su nombre accesible
- [x] #2 Escape en logica deselecciona el nodo como en escena (o se nombra la diferencia en ayuda)
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre e707e82 (worker: spec teclado 5/5). El foco caia a body en cada cambio de modo y Escape en logica no deseleccionaba. Ahora cada modo recibe foco en destino nombrado reutilizando el patron de dialogos, y Escape deselecciona el nodo igual que en escena.
<!-- SECTION:FINAL_SUMMARY:END -->
