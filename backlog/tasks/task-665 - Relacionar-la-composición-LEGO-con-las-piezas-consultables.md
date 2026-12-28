---
id: TASK-665
title: Relacionar la composición LEGO con las piezas consultables
status: Done
assignee: []
created_date: '2026-12-28T09:38:30Z'
updated_date: '2026-12-28T11:31:52Z'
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
- [x] #1 El ejemplo resuelve gallery.platformer-kit y muestra disponibilidad, preparación y evidencia por separado.
- [x] #2 Una pieza sin evidencia sigue sin acreditarse aunque figure en el catálogo.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Correspondencia nivel LEGO/tipo real documentada junto a PieceKind (sin ampliar el enum) y ejemplo ejecutable de consulta gallery.platformer-kit con disponibilidad/preparación/evidencia separadas; pieza sin evidencia no se acredita. Evidencia: cargo test -p editor-application discovery -> 17+1+4 passed (supervisor reverificado). Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
