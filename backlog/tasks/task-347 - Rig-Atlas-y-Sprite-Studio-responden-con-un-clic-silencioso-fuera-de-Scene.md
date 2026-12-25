---
id: TASK-347
title: Rig, Atlas y Sprite Studio responden con un clic silencioso fuera de Scene
status: Done
assignee: []
created_date: '2026-12-24T19:31:45Z'
updated_date: '2026-12-25T09:19:50Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 347000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Los items de menu están siempre habilitados con fallback vacio (frontend/src/data/menus.ts:382), el toggle solo voltea estado (useSceneHandlers.ts:1746) y el panel solo se renderiza en modo scene (AppShell.tsx:677): en logic/code/play el clic no produce nada visible. Hay que dar feedback: deshabilitar con el motivo visible o cambiar al modo Scene al abrir el estudio, con el mismo comportamiento en los tres estudios.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Abrir un estudio desde cualquier modo produce un resultado visible (panel abierto en Scene o item deshabilitado con motivo)
- [x] #2 El comportamiento es idéntico en Rig Studio, Atlas Studio y Sprite Studio
<!-- AC:END -->
