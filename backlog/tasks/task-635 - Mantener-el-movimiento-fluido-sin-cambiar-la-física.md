---
id: TASK-635
title: Mantener el movimiento fluido sin cambiar la física
status: To Do
assignee: []
created_date: '2026-12-27T20:19:25Z'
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
