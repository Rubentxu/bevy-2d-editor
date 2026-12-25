---
id: TASK-116
title: Clic de pintado en TileCanvas fiable con tileset sin decodificar
status: Done
assignee: []
created_date: '2026-12-14T22:21:18Z'
updated_date: '2026-12-25T09:19:15Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-99
priority: medium
type: task
ordinal: 116000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Limitacion 5 de TASK-96: TileCanvas dimensiona el canvas al cargar la imagen del tileset; con image_ref sin decodificar el clic en canvas no es fiable. Hoy la ruta determinista son los controles de celda del panel (TASK-96), que ejercitan el mismo paintTile/eraseTile.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Pintar por clic en el canvas funciona en E2E real: celda pintada observable y persistida tras recargar
- [x] #2 O bien el canvas deja de ofrecerse como superficie de pintado sin alternativa honesta visible en UI
- [x] #3 Gate en verde en dos ejecuciones consecutivas; regresion task96 en verde
<!-- AC:END -->

## Cierre (2026-12-15)

AC1: TileCanvas dimensionado desde la geometria de la rejilla (sin depender de la imagen decodificada), mapeo de clic escalado por la caja renderizada y celdas pintadas dibujadas; clic real pinta y persiste tras recargar (cross-check por bridge). Gate task116 x2 + regresion task96 en verde.

Evidencia: corrida PipelineK completa local SUCCESS sobre `5549200` (run `51c306b1-3d07-43c5-8fef-91c1a03291c7`, FULL_EXIT=0) tras dos intentos fallidos solo por contencion de otra sesion en esta maquina compartida (runs sellados ajenos; cada config afectada verde en aislamiento). Integracion por cherry-pick desde las ramas de worker; el codigo llego a origin/main con los pushes de backlog en la misma cadena y el gate verde lo valida sobre la revision exacta pusheada.
