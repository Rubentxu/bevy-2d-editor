---
id: TASK-636
title: Evitar rebotes desplazados y cruces rápidos invisibles
status: To Do
assignee: []
created_date: '2026-12-27T20:19:35Z'
labels: []
dependencies:
  - TASK-633
priority: high
ordinal: 636000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
SIM-08 · Corregir exceso de recorrido en la nueva versión y aplicar barrido relativo donde el caso lo exija.
enemy_patrol, collision, sensores y match_state
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-578, TASK-203
R18 niveles 3 y 5 más caso sintético de alta velocidad.
Fuente: Bevy-2D-R22-Rust.zip (SIM-08), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 La patrulla de rango 100 permanece en límites y conserva distancia al girar.
- [ ] #2 Una trayectoria que cruza por completo enemigo, moneda o puerta entre pasos tiene resultado definido. Una trayectoria cercana sin cruce no activa nada.
- [ ] #3 Medir coste y conservar replays históricos y orden de desenlaces.
<!-- AC:END -->
