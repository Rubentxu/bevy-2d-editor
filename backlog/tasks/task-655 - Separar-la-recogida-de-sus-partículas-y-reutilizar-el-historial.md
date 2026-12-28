---
id: TASK-655
title: Separar la recogida de sus partículas y reutilizar el historial
status: Done
assignee: []
created_date: '2026-12-28T09:36:54Z'
updated_date: '2026-12-28T11:19:42Z'
labels:
  - fisica
  - r24
  - r24-06
dependencies:
  - TASK-650
priority: medium
ordinal: 655000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-06 · pickup_collision_system mezcla contacto, despawn y Sprite. Crea un conjunto temporal y vuelve a recorrer los objetos incluso tras ordenar su retirada.
Emitir el hecho de recogida para la presentación opcional. Conservar el despawn antes del recuento de match_state.rs:311 y reutilizar almacenamiento local para supervivientes en una pasada.
Antecedentes TASK-636
Base 1245cc5 · crates/gameplay-runtime/src/collision.rs:148
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Con efectos activados o desactivados coinciden tick de recogida, puntuación y victoria. Solo se observa una ráfaga por objeto con efectos activos. Comparar coste antes y después con el caso de R24-17a.
- [x] #2 Tras reiniciar, una entidad nueva no hereda posición previa. Ningún objeto retirado queda en el siguiente historial ni se puntúa dos veces.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
pickup_collision_system solo decide/despawn y emite PickupCollected; pickup_burst_spawn_system consume el hecho (efectos activables con PickupBurstEnabled); historial en una pasada con Local reutilizado y generaciones. Evidencia: suite gameplay-runtime 148 passed y corrida release del harness de TASK-650 reproducida por el supervisor (n=1000 scan 2062 calls/117100 B, delta bytes scan ~-25% vs baseline 153832 B; predicted=collected=score=10, bursts=60). match_state sin tocar. Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
