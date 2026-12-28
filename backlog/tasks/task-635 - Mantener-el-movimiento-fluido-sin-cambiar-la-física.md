---
id: TASK-635
title: Mantener el movimiento fluido sin cambiar la física
status: Done
assignee: []
created_date: '2026-12-27T20:19:25Z'
updated_date: '2026-12-28T00:21:13Z'
labels: []
dependencies:
  - TASK-611
priority: medium
ordinal: 635000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
SIM-07 · Interpolar posiciones exclusivamente visuales y acotar recuperación ante suspensión.
presentación de cámara, sprites y pausa
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-578, TASK-584
Captura y trazas con render y sin él.
Fuente: Bevy-2D-R22-Rust.zip (SIM-07), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Con 30, 60, 120, 144 FPS e intervalos irregulares se mantienen mismos eventos y tick terminal.
- [ ] #2 Teleport, respawn y cambio de escena limpian interpolación. Volver de pestaña suspendida no acelera el juego.
- [ ] #3 Medir coste por paso y retraso acumulado en la misma máquina.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Movimiento fluido sin tocar la física: capa visual nueva (visual_interpolation.rs) que solo lee Transform y guarda copias prev/curr por actor; el grabador nunca toma &mut Transform de un actor ni escribe acumuladores. El consumidor aplicado es la cámara en preview y play-window (único Transform que escribe; ningún sistema de simulación lo consulta); los sprites conservan su Transform físico y su posición visual se expone en lectura vía visual_position(). Verde: matriz 30/60/120/144 + irregular con/sin capa (10 runs) con mismo tick terminal (20), misma x terminal y mismo tick de evento; teleport/respawn/cambio de escena limpian por snap/poda; suspensión acotada (frame clampado a 0.25s, hueco de 5s ≤3 ticks, sin aceleración al volver). Medido en esta máquina: paso físico ≈1,65ms (frío≈caliente), capa visual 32,8µs/frame con 52 tracks, retraso acumulado máx 100ms (un tick, por construcción). Verificado supervisor: visual_interpolation_635 5/5. Commit 2b78a79. NOT_RUN: ventana nativa/WASM con display real y pestaña suspendida real (ruta ejercitada vía gemela headless + reloj manual); gates PipelineK.
<!-- SECTION:FINAL_SUMMARY:END -->
