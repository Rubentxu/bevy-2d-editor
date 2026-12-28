---
id: TASK-664
title: Separar interpretación y envío de actuadores
status: To Do
assignee: []
created_date: '2026-12-28T09:38:20Z'
labels:
  - logic-bricks
  - r24
  - r24-10b
dependencies: []
priority: medium
ordinal: 664000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-10b · La traducción de puertos y campos se mezcla con la escritura en actuator_bus.
Extraer la decisión pura de apply_impulse y reutilizar el tipo de salida actual. Mantener el envío al bus en un adaptador único. Conservar la explicación del sensor que originó el impulso.
Antecedentes TASK-612
Base 1245cc5 · crates/editor-bevy/src/logic_evaluator.rs:794
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Una activación válida deja un solo impulso dirigido al actor original, también en headless.
- [ ] #2 Una acción vacía o falsa deja el bus sin impulso al reevaluar.
<!-- AC:END -->
