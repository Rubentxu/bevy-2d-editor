---
id: TASK-381
title: Actualizar la asercion WebMCP del snapshot tras desgatear playtest en 369
status: Done
assignee: []
created_date: '2026-12-24T22:34:00Z'
updated_date: '2026-12-25T09:19:52Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: low
type: task
ordinal: 381000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
TASK-378 detecto al ejecutar task269 que su tercer test (WebMCP) falla en snapshot declares the wasm playtest NOT_RUN lane: en HEAD GRAPHIC_PLAYGROUND_NOT_RUN ya no contiene graphic-playtest porque TASK-369 desgateo el nucleo playtest para wasm32 y el snapshot dejo de declararlo not_run. Es preexistente a 378 (su diff no toca snapshot_at). Hay que actualizar la asercion del spec a la semantica actual de 369 (playtest ya no es lane NOT_RUN en el snapshot grafico; sigue siendolo documentalmente para playback contra documento de usuario, que es otra superficie) y dejar el test en verde sin trabajar el spec.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 task269 completo en verde (3/3) sin relajar otras aserciones
<!-- AC:END -->
