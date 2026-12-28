---
id: TASK-655
title: Separar la recogida de sus partículas y reutilizar el historial
status: To Do
assignee: []
created_date: '2026-12-28T09:36:54Z'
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
- [ ] #1 Con efectos activados o desactivados coinciden tick de recogida, puntuación y victoria. Solo se observa una ráfaga por objeto con efectos activos. Comparar coste antes y después con el caso de R24-17a.
- [ ] #2 Tras reiniciar, una entidad nueva no hereda posición previa. Ningún objeto retirado queda en el siguiente historial ni se puntúa dos veces.
<!-- AC:END -->
