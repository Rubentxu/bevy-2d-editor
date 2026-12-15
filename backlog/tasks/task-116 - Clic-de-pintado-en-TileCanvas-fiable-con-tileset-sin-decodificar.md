---
id: TASK-116
title: Clic de pintado en TileCanvas fiable con tileset sin decodificar
status: In Progress
assignee: []
created_date: '2026-12-14T22:21:18Z'
labels:
  - ux
  - gui
dependencies:
  - TASK-99
priority: medium
ordinal: 116000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Limitacion 5 de TASK-96: TileCanvas dimensiona el canvas al cargar la imagen del tileset; con image_ref sin decodificar el clic en canvas no es fiable. Hoy la ruta determinista son los controles de celda del panel (TASK-96), que ejercitan el mismo paintTile/eraseTile.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Pintar por clic en el canvas funciona en E2E real: celda pintada observable y persistida tras recargar
- [ ] #2 O bien el canvas deja de ofrecerse como superficie de pintado sin alternativa honesta visible en UI
- [ ] #3 Gate en verde en dos ejecuciones consecutivas; regresion task96 en verde
<!-- AC:END -->


## Estado (2026-12-15)

Worker asignado en worktree aislado (clic de pintado en TileCanvas con tileset sin decodificar; AC1 o AC2 honesta).
