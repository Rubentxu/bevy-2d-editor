---
id: TASK-691
title: Unificar Vec2, Color y Anchor duplicados en document.rs
status: To Do
assignee: []
created_date: '2026-12-28T12:43:06Z'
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
- [ ] #1 Vec2, Color y Anchor de ambos document.rs se caracterizan en serde, Default y rasgos públicos y se reexporta miembro a miembro solo donde coincidan.
- [ ] #2 Si hay diferencias legítimas se usa conversión explícita; escenas históricas comparadas antes y después.
<!-- AC:END -->
