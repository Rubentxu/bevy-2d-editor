---
id: TASK-691
title: Unificar Vec2, Color y Anchor duplicados en document.rs
status: Done
assignee: []
created_date: '2026-12-28T12:43:06Z'
updated_date: '2026-12-28T14:25:25Z'
labels:
  - document
  - r25
  - r25-21
dependencies: []
priority: low
ordinal: 691000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-21 · crates/editor-bevy/src/document.rs:31-82 y crates/editor-model/src/document.rs:15-80 definen Vec2, Color y Anchor en paralelo. Caracterizar serde, Default y rasgos públicos antes de unificar.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Vec2, Color y Anchor de ambos document.rs se caracterizan en serde, Default y rasgos públicos y se reexporta miembro a miembro solo donde coincidan.
- [x] #2 Si hay diferencias legítimas se usa conversión explícita; escenas históricas comparadas antes y después.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Vec2, Color y Anchor caracterizados (serde/Default/rasgos idénticos en ambos) y editor-bevy pasa a reexportar los de editor-model miembro a miembro; sin diferencias legítimas no hace falta conversión y el formato serde no cambia. Evidencia: tests document en ambos crates exit 0 reverificados (39+40 passed, incluidos shapes serde exactos, roundtrip de escena histórica byte-idéntico e identidad de tipos) y corpus de migración del worker 8 passed. Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
