---
id: TASK-364
title: Foco Tab desordenado y outline invisible en controles Move
status: In Progress
assignee: []
created_date: '2026-12-24T19:39:15Z'
updated_date: '2026-12-24T19:57:40Z'
labels:
  - ux
dependencies: []
priority: medium
ordinal: 364000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido real con Tab: el primer Tab cae en los controles de zoom del lienzo (viewport-zoom-in), la secuencia salta zoom, dock inferior, paneles, y los desplegables Move muestran outline:none mientras el resto usa outline solido de 2px (volcado en la auditoria phase4-tab.json). Hay que ordenar el recorrido de foco por zonas visibles en orden de lectura, con outline siempre visible en todo control enfocable, sin quitar el atajo de zoom para quien lo usa por teclado.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El primer Tab llega a una accion principal visible, no a un control de zoom
- [ ] #2 Todo control enfocable muestra un outline de foco visible al recibirlo (sin outline:none en Move)
- [ ] #3 El zoom sigue siendo alcanzable por teclado con un orden documentado en la cheat sheet
<!-- AC:END -->
