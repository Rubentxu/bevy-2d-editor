---
id: TASK-659
title: Compartir la gramática de controles de Play y Player
status: To Do
assignee: []
created_date: '2026-12-28T09:37:32Z'
labels:
  - adaptadores
  - r24
  - r24-09a
dependencies: []
priority: medium
ordinal: 659000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-09a · parse_token repite el código de crates/editor-bevy/src/bin/play-scene.rs:95.
Extraer la gramática de acciones a una función Rust común y mantener la lectura de argumentos en cada binario.
Antecedentes TASK-637
Base 1245cc5 · crates/editor-bevy/src/bin/play-window.rs:508
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Ambos traducen RJ, LJ, NONE y RESTART a la misma secuencia y aceptan los alias históricos.
- [ ] #2 Un token desconocido falla con el mismo detalle en los dos ejecutables.
<!-- AC:END -->
