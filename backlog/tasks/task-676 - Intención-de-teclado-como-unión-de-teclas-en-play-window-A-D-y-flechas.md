---
id: TASK-676
title: Intención de teclado como unión de teclas en play-window (A/D y flechas)
status: Done
assignee: []
created_date: '2026-12-28T12:40:30Z'
updated_date: '2026-12-28T13:02:38Z'
labels:
  - play-window
  - r25
  - r25-06
dependencies: []
priority: medium
ordinal: 676000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-06 · crates/editor-bevy/src/bin/play-window.rs:751 escribe A/D sobre las flechas y las libera al soltar la tecla alternativa; el helper de :493 probado en :3244 usa otra lógica. Calcular intención como unión de teclas sin reescribir el dispositivo.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La intención se calcula como unión de teclas sin reescribir el dispositivo, con la misma lógica que el helper probado.
- [x] #2 Pulsación simultánea y liberación en ambos órdenes, pausa y pérdida de foco probadas; confirmación en ventana como complemento de TASK-638.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
capture_keyboard_intention (PreUpdate) calcula la unión flecha||A/D con el helper probado sin reescribir el dispositivo; proyección a flechas solo FixedUpdate para el lector legacy y restauración PostUpdate; reset en pausa/foco/restart. Evidencia: suite del bin play-window -> 38 passed reverificada (simultaneidad, liberación en ambos órdenes, pausa/foco). NOT_RUN: confirmación en ventana real sin display (complemento de TASK-638). Incluye restaurar pub mod play_script en lib.rs (omitido en 6ca50b5). Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
