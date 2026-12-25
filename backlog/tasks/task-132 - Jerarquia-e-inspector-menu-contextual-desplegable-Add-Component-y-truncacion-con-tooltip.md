---
id: TASK-132
title: >-
  Jerarquia e inspector: menu contextual, desplegable Add Component y truncacion
  con tooltip
status: Done
assignee: []
created_date: '2026-12-16T12:41:35Z'
updated_date: '2026-12-25T09:19:17Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 132000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgos TASK-129: D3 (defecto media) menu contextual de jerarquia no cierra con Escape, tapa filas e intercepta clics y sobresale del panel (08-context-menu-1920.png, 08b, 09); D7 (defecto media) desplegable Add Component se sale por abajo del viewport sin volteo (05-addcomponent-dropdown-1920.png); F5/R5 (friccion) nombre e id truncados sin tooltip cuando el badge Open Logic roba ancho (02-hero-selected-1920.png, scrollWidth 260 > 156). Alcance: menu contextual (cierre Escape + volteo/clamp dentro del panel), dropdown de schemas (flip-up o clamp con scroll), filas de jerarquia (elipsis + title/tooltip en nombre e id). Verificar: capturas de las tres secuencias; specs de jerarquia/inspector en verde.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Escape cierra el menu contextual y el menu no sobresale del panel
- [x] #2 Add Component muestra todas las opciones dentro del viewport siempre
- [x] #3 Nombre e id largos muestran elipsis con tooltip completo al hover
- [x] #4 Specs de jerarquia e inspector en verde
<!-- AC:END -->

## Cierre (supervisor, 2026-12-16)
- Integrado 4479d1f. Verificacion visual: after-B (dropdown volteado arriba, 6 schemas visibles) y after-A (menu contextual dentro del panel) inspeccionadas por el supervisor. Specs hierarchy/inspector 19 passed + adyacentes 24 (worker).
