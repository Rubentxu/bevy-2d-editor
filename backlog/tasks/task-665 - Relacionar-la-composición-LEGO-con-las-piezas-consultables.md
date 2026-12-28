---
id: TASK-665
title: Relacionar la composición LEGO con las piezas consultables
status: To Do
assignee: []
created_date: '2026-12-28T09:38:30Z'
labels:
  - composicion
  - r24
  - r24-11
dependencies: []
priority: low
ordinal: 665000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-11 · PieceKind representa espacios de identidad y mezclarlo con niveles de composición rompería consultas.
Documentar la correspondencia de primitiva, operación, capacidad, receta, blueprint, kit, proyecto, artefacto y recibo con tipos reales o conceptos sin tipo propio. Añadir un ejemplo de consulta del kit existente sin ampliar el enum.
Antecedentes TASK-594
Base 1245cc5 · crates/editor-application/src/discovery.rs:771
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El ejemplo resuelve gallery.platformer-kit y muestra disponibilidad, preparación y evidencia por separado.
- [ ] #2 Una pieza sin evidencia sigue sin acreditarse aunque figure en el catálogo.
<!-- AC:END -->
