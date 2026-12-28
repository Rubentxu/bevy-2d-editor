---
id: TASK-634
title: Explicar en la interfaz la primera divergencia de un replay
status: Done
assignee: []
created_date: '2026-12-27T20:19:15Z'
updated_date: '2026-12-28T00:23:32Z'
labels: []
dependencies:
  - TASK-612
  - TASK-633
  - TASK-627
priority: high
ordinal: 634000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
AF-04 · Reutilizar ventana de divergencia y huella de mundo. Separar verificación de paquete, simulación y partida interactiva.
inspect_replay, Game Inspector y API Rust
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-254, TASK-590
Control rojo y positivo de R19.
Fuente: Bevy-2D-R22-Rust.zip (AF-04), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El contraste detecta una entrada, un collider y una revisión incompatibles. Indica primer tick, entidad y campo.
- [ ] #2 GUI y API Rust abren la misma ventana temporal sin transferir toda la sesión por defecto.
- [ ] #3 Mantener eventos y resultado exactos, tolerancia documentada para coordenadas y sin exigir igualdad binaria interplataforma.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
La primera divergencia de replay se explica en GUI y API Rust sin segundo comparador: DivergenceReport.window/render_window en replay.rs (run_inspection/inspect_replay_with_window) con sobre unificado (contrast/temporal_window/verification_layers) en playtest.rs y visor en Playground. Verde: entrada manipulada → tick 1, Player, translation.x; collider cambiado → tick de aterrizaje 5, translation.y esperado −244 real −224; revisión incompatible (desconocida o contradictoria versión/tick_dt) → contraste de paquete en tick 0 con campo header.…; GUI y API abren la misma ventana ≤2r+1 ticks sin clave de sesión (spec real de navegador TASK-369 en puerto propio 53634: [[0,verified],[1,divergent],[2,not_reached]] igual en bridge y reporte); grabación intacta verifica exacta con tolerancia de coordenadas 1e-4 documentada y sin exigir igualdad binaria interplataforma. Verificado supervisor: task634_contrast 4/4. Commit 7dd9b9a (patch filtrado por hunks: los hunks rustfmt de la otra sesión en playtest/playground quedaron fuera, intactos en el árbol). NOT_RUN: binario WASM commiteado no reconstruido (gitignored; dev usado y restaurado); variante documental sin test nuevo dedicado (comparte código, cubierta por tests documentales); gates PipelineK. Las capas paquete/simulación quedan separadas de la interactiva (siempre not_run).
<!-- SECTION:FINAL_SUMMARY:END -->
