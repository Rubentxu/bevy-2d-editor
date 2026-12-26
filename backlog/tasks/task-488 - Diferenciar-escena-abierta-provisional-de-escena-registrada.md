---
id: TASK-488
title: Diferenciar escena abierta provisional de escena registrada
status: Done
assignee: []
created_date: '2026-12-26T10:02:37Z'
updated_date: '2026-12-26T11:40:52Z'
labels:
  - deuda-tecnica
  - r10-backlog
  - area:frontend
  - clase:task
  - oleada:r10-backlog
dependencies: []
priority: medium
type: task
ordinal: 488000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R10-H · TASK-454,458,28. useScenes.ts:73–113 y useSceneHandlers.ts:785–808. Hipótesis de primer guardado y destino sintético. Evidencia y alcance completo: paquete Bevy-2D-R10-backlog.zip, plan.md apartado R10-H y anexos. Oleada consolidada R9+R10: las 12 de R9 ya estan en el tablero como TASK-469..480.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Caracterizar Ctrl+S y Save As de documento inicial no persistido, pestaña provisional y escena registrada. Definir comportamiento y conservar cancelación
- [x] #2 Una entrada provisional no se confunde con un destino persistido; cambio, rename y borrado verifican identidad del registro o resolución explícita
- [x] #3 Tras guardar, pestaña y documento se reconcilian sin duplicación ni pérdida de dirty. Probar actualización fuera de orden; reusar lectura coherente
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre df53f66 (worker: spec 2 passed, regresiones 454/458 verdes). La hipotesis era real: Ctrl+S sobre la escena provisional guardaba directo saltando el modal de primer guardado, rename/delete/discard iban al backend con el id sintetico. discriminante provisional + guardas de identidad; tras guardar, reconciliacion a una unica pestana registrada sin perder dirty. Cambio provisional->registrada apenas alcanzable cubierto por construccion: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
