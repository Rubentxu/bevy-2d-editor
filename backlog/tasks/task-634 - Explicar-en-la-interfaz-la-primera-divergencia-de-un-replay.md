---
id: TASK-634
title: Explicar en la interfaz la primera divergencia de un replay
status: To Do
assignee: []
created_date: '2026-12-27T20:19:15Z'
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
