---
id: TASK-107
title: 'Endurecer patrones (a)(b)(d) en specs dentro de CI: menus, foco y dialogos'
status: To Do
assignee: []
created_date: '2026-12-14T22:20:26Z'
labels:
  - ux
  - gui
  - tests
dependencies:
  - TASK-99
priority: medium
ordinal: 107000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 3 del inventario: (a) clics de menu ciegos sin guardar en task83, task89, task31, task69, task72; (b) focus+teclado sin verificar foco en task42, task32, task67, task73; (d) 14 specs CI con dialogos sin ninguna asercion de foco (expectActive de task42 solo existe ahi). Patron ya diagnosticado: toggle+hover 200ms, foco robado por callbacks.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cero ocurrencias sin guardar de patrones (a) y (b) en los archivos listados segun los grep del informe
- [ ] #2 expectActive o toBeFocused en los flujos de dialogo de los 14 specs CI senalados
- [ ] #3 Gates afectados en verde en dos ejecuciones consecutivas sobre la misma revision
<!-- AC:END -->
