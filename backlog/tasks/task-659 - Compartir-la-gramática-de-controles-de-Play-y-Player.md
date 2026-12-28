---
id: TASK-659
title: Compartir la gramática de controles de Play y Player
status: Done
assignee: []
created_date: '2026-12-28T09:37:32Z'
updated_date: '2026-12-28T11:12:14Z'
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
- [x] #1 Ambos traducen RJ, LJ, NONE y RESTART a la misma secuencia y aceptan los alias históricos.
- [x] #2 Un token desconocido falla con el mismo detalle en los dos ejecutables.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Gramática de tokens única en play_script.rs (parse_token/parse_script sobre TickInput); play-window y play-scene conservan su argv. Evidencia: bins play-window/play-scene compilan y tests play_script -> 3 passed (supervisor reverificado). Commit 6ca50b5.
<!-- SECTION:FINAL_SUMMARY:END -->
