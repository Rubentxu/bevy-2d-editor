---
id: TASK-683
title: Función compartida de jerarquía en editor-model
status: To Do
assignee: []
created_date: '2026-12-28T12:41:43Z'
labels:
  - editor-model
  - r25
  - r25-13
dependencies: []
priority: medium
ordinal: 683000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-13 · crates/editor-bevy/src/processor.rs:307 y crates/editor-application/src/authoring.rs:247 repiten el recorrido de padres y buscan linealmente por ancestro. Función compartida de jerarquía en editor-model.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Función compartida de jerarquía en editor-model reutilizando el índice por lote cuando compense.
- [ ] #2 Distingue padre ausente, ciclo introducido y ciclo previo con conjunto visitado; cadena larga, autorreferencia y árbol válido probados en GUI y CLI.
<!-- AC:END -->
