---
id: TASK-596
title: Mantener la identidad del actor y el estado del grafo al cambiar de sesión
status: To Do
assignee: []
created_date: '2026-12-27T20:13:19Z'
labels: []
dependencies:
  - TASK-593
priority: high
ordinal: 596000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
BR-07 · Reducir el puerto del evaluador a los datos que consume. Usar el ID estable del cargador en lugar del nombre visible. Mantener el evaluador y las cuatro recetas actuales.
WindowLogicSession, resolución de bindings y bus
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-24, TASK-579, TASK-576
Logic-Bricks.md LB2 y play-window.rs 1445–1639, 1805–1815.
Fuente: Bevy-2D-R22-Rust.zip (BR-07), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Dos actores homónimos con la misma receta reciben únicamente sus propias señales y conservan sus propios estados.
- [ ] #2 Dos sesiones, recarga y reinicio no mezclan historial, eventos ni cachés. Ningún puerto ajeno a la evaluación resulta necesario.
- [ ] #3 Un grafo de usuario con identificador nuevo se carga por revisión o falla explícitamente antes de jugar.
<!-- AC:END -->
