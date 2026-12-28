---
id: TASK-676
title: Intención de teclado como unión de teclas en play-window (A/D y flechas)
status: To Do
assignee: []
created_date: '2026-12-28T12:40:30Z'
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
- [ ] #1 La intención se calcula como unión de teclas sin reescribir el dispositivo, con la misma lógica que el helper probado.
- [ ] #2 Pulsación simultánea y liberación en ambos órdenes, pausa y pérdida de foco probadas; confirmación en ventana como complemento de TASK-638.
<!-- AC:END -->
