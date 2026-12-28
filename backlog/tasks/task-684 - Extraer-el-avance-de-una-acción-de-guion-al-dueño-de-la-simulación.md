---
id: TASK-684
title: Extraer el avance de una acción de guion al dueño de la simulación
status: Done
assignee: []
created_date: '2026-12-28T12:41:54Z'
updated_date: '2026-12-28T14:31:29Z'
labels:
  - play-script
  - r25
  - r25-14
dependencies: []
priority: medium
ordinal: 684000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-14 · crates/editor-bevy/src/bin/play-scene.rs:392 y play-window.rs:2928 repiten 44 líneas del bucle de guion; el parser ya se comparte (TASK-659). Extraer el avance de una acción al dueño de la simulación.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El avance de una acción se extrae al dueño de la simulación, con token y paso físico como tipos distintos.
- [x] #2 Se conservan reinicio tras terminal, salto de un solo flanco, cadencias 10/60 Hz y salida textual histórica.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
advance_action extraído a play_script.rs sobre ScriptStepRunner (impl HeadlessRunner en nativo), consumido por play-scene y por ambos bucles de play-window; ScriptToken (100ms) y PhysicalStep (cadencia de la versión, sin constructor público) son tipos distintos y el flanco de salto no es falsificable. Evidencia: play_script 12 passed reverificado, bins compilan del worker y corridas headless con trazas idénticas y win.txt histórico win 3/3. NOT_RUN: suite completa de editor-bevy y build wasm. Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
