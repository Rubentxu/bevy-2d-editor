---
id: TASK-611
title: Ejecutar el mismo paso de mundo en Play, Player y pruebas
status: To Do
assignee: []
created_date: '2026-12-27T20:15:28Z'
labels: []
dependencies:
  - TASK-599
priority: high
ordinal: 611000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
L17-14 · Centralizar el registro de sistemas, la autoridad del reloj y el orden de eventos. Corregir el desfase de puntuación y la diferencia entre frecuencias de R18 sin borrar la historia de los replays.
preview_runtime.rs, enemy_patrol.rs, collision.rs y match_state.rs
Una persona implementa en copia aislada. Otra reproduce el caso de aceptación. Conservar evidencia antes y después.
Antecedentes TASK-578, TASK-576, TASK-590
R18/main.log y R19/control.log frente a qa.log. Comparar a igual versión. Dos derrotas legítimas con guiones antiguos a 60 Hz. Usar alternativas para victoria.
Fuente: Bevy-2D-R22-Rust.zip (L17-14), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Garantizar recogida antes de evaluación del marcador. Comparar en el mismo instante, sin equiparar número de frame con tiempo físico.
- [ ] #2 Conservar un paso común para plataformas, patrulla y contactos. Variar la frecuencia de dibujo manteniendo la versión física y las entradas por tick. Comparar posición, puntuación, contactos y desenlace.
- [ ] #3 Probar cruce rápido con enemigo y paso por puerta. No ocultar la colisión reduciendo su tamaño. Conservar controles de Forest Adventure y criterios originales.
- [ ] #4 Preservar la semántica de 10 Hz para grabaciones históricas. A 60 Hz comparar cada tick en diez casos R19 y detener la simulación en el primer resultado terminal.
<!-- AC:END -->
