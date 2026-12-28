---
id: TASK-650
title: Medir el coste real de recoger objetos en Bevy
status: To Do
assignee: []
created_date: '2026-12-28T09:36:07Z'
labels:
  - r24
  - r24-17a
  - rendimiento
dependencies: []
priority: medium
ordinal: 650000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-17a · El test existente mide geometría aislada. Faltan asignaciones y latencia del sistema completo.
Medir en release el sistema completo con 0, 100 y 1000 objetos. Registrar calentamiento, repeticiones, p50, p95 y asignaciones por tick.
Antecedentes TASK-636
Base 1245cc5 · crates/gameplay-runtime/src/collision.rs:481
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 La línea base separa preparación y simulación, documenta semilla y confirma la puntuación y el número de recogidas.
- [ ] #2 Descartar comparaciones con resultados funcionales distintos o perfiles incompatibles. Mantener las mediciones de reloj fuera de los tests rápidos.
<!-- AC:END -->
