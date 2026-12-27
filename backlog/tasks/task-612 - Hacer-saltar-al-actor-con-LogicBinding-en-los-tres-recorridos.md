---
id: TASK-612
title: Hacer saltar al actor con LogicBinding en los tres recorridos
status: To Do
assignee: []
created_date: '2026-12-27T20:15:37Z'
labels: []
dependencies:
  - TASK-593
  - TASK-611
  - TASK-600
  - TASK-596
priority: high
ordinal: 612000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
BR-02 · Compartir la evaluación de lga_recipe_jump sin introducir dependencia circular. El controlador produce intenciones y un único integrador actualiza la posición.
logic_evaluator, play-window, preview_runtime y adaptador del harness
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-555, TASK-576, TASK-578, TASK-579
logic-window.log y play-window.rs 3029–3110. La caracterización original usa secuencias distintas.
Fuente: Bevy-2D-R22-Rust.zip (BR-02), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Una cinta idéntica con reposo, Space, ArrowUp y dirección mueve y aterriza al actor sin PlayerController en los tres recorridos.
- [ ] #2 Una entidad con controlador y lógica exige dueño explícito. No duplicar impulso ni desplazamiento.
- [ ] #3 Conservar el caso rojo histórico y comprobar recarga desde cero sin estado residual.
<!-- AC:END -->
