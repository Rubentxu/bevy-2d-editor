---
id: TASK-664
title: Separar interpretación y envío de actuadores
status: Done
assignee: []
created_date: '2026-12-28T09:38:20Z'
updated_date: '2026-12-28T10:41:14Z'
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
- [x] #1 Una activación válida deja un solo impulso dirigido al actor original, también en headless.
- [x] #2 Una acción vacía o falsa deja el bus sin impulso al reevaluar.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
decide_apply_impulse pura (gate TASK-147d + traducción) con ActuatorOutput actual y sensor_explanation conservada; submit_impulse_decision único adaptador de envío. Evidencia: cargo test -p editor-bevy --lib logic_evaluator -> 70 passed (65 previos + 5 nuevos; supervisor reverificado en árbol compartido tras cerrar 657). Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
