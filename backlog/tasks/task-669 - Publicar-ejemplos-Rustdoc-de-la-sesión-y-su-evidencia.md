---
id: TASK-669
title: Publicar ejemplos Rustdoc de la sesión y su evidencia
status: Done
assignee: []
created_date: '2026-12-28T09:39:09Z'
updated_date: '2026-12-28T11:40:07Z'
labels:
  - r24
  - r24-18
  - rustdoc
dependencies:
  - TASK-645
  - TASK-648
  - TASK-653
priority: low
ordinal: 669000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-18 · Los comentarios locales del servicio y del recibo deben reflejar las nuevas reglas de mutación y verificación.
Añadir a la API pública ejemplos compilables de inspección, reintento y lectura de evidencia. Enlazar la política de revisión y limitar cada garantía al comportamiento demostrado.
Antecedentes TASK-627
Base 1245cc5 · crates/editor-bevy/src/runtime_service.rs:142
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Ejecutar los doctests con las características requeridas por el servicio y comprobar una repetición idempotente.
- [x] #2 El ejemplo distingue una ejecución vinculada con aserción fallida de una victoria verificada.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Rustdoc del módulo/servicio/dispatch con política de revisión enlazada (647), precedencia idempotencia (648) y lectura de evidencia valid vs derived_validation (645); tres ejemplos ejecutables reales. Evidencia: cargo test -p editor-bevy --doc runtime_service -> 3 passed (supervisor reverificado). Solo documentación (+405 líneas doc). Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
