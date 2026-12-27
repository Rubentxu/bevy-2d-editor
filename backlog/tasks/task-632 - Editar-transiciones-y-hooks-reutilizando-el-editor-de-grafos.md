---
id: TASK-632
title: Editar transiciones y hooks reutilizando el editor de grafos
status: To Do
assignee: []
created_date: '2026-12-27T20:18:56Z'
labels: []
dependencies:
  - TASK-630
  - TASK-593
priority: medium
ordinal: 632000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
SES-03 · Separar topología de pantalla, reglas de campaña y grafo de comportamiento. Reutilizar validación de conexiones y edición reversible.
GraphKernel, vistas de flujo y enlaces de Logic Bricks
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-24, TASK-232, TASK-255
R20 y demo reproducible con inspector.
Fuente: Bevy-2D-R22-Rust.zip (SES-03), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Conectar entrada, carga, ready, salida y liberación con condiciones tipadas. Un error identifica origen y destino.
- [ ] #2 Editar, deshacer y reabrir preserva el flujo y los grafos legacy.
- [ ] #3 Enemigo en patrulla y personaje en salto mantienen estados independientes. Al salir no se reactivan hooks viejos.
<!-- AC:END -->
