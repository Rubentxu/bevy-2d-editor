---
id: TASK-135
title: >-
  Modo compacto y responsive: jerarquia descubrible, Play unico, bienvenida y
  cheatsheet a 800px
status: Done
assignee: []
created_date: '2026-12-16T12:41:59Z'
updated_date: '2026-12-25T09:19:17Z'
labels:
  - ux
  - gui
  - responsive
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 135000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgos TASK-129: R1 (responsive media) a <=1024px la jerarquia queda oculta tras el tab Outline (un usuario nuevo no la encuentra; la sonda la fallo dos veces), doble Play simultaneo (menubar + mode-context-bar) y tab Properties apinado (40-initial-800.png, 75-inspector-800.png); R2 bienvenida a 800x600 con acciones bajo el pliegue (61-welcome-800.png); R3 barra de estado partida en dos lineas a 800px (48-right-min-800.png); R4 cheatsheet mas alta que el viewport a 800x600 (45-cheatsheet-800.png). Alcance: layout compacto (descubribilidad de jerarquia, un solo Play visible, Properties usable), dialogos con alto maximo y scroll interno visible (welcome, cheatsheet), status bar sin partir etiquetas. Verificar: capturas a 1024x600 y 800x600 de cada superficie; specs responsive/compact en verde.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A <=1024 la jerarquia es descubrible sin conocer el tab Outline (o el tab se anuncia claro) y hay un solo Play
- [x] #2 A 800x600 las acciones de bienvenida y el cierre de cheatsheet son visibles sin scroll ciego
- [x] #3 La barra de estado no parte etiquetas a 800px
- [x] #4 Specs de modo compacto/responsive en verde
<!-- AC:END -->

## Cierre (supervisor, 2026-12-16)
- Integrado: c88e1fa.
- Verificado a 800px por el supervisor: tab Hierarchy con punto de seleccion, un solo Play, welcome con acciones visibles, cheatsheet capada, status bar en una linea. 69 tests verdes (worker).
