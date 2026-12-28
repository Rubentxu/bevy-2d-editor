---
id: TASK-681
title: Reducir el puerto de editor del Player a actuadores y registro de activación
status: Done
assignee: []
created_date: '2026-12-28T12:41:20Z'
updated_date: '2026-12-28T13:32:13Z'
labels:
  - logic-evaluator
  - r25
  - r25-11
dependencies: []
priority: medium
ordinal: 681000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-11 · crates/editor-bevy/src/bin/play-window.rs:1752-1954 implementa un puerto de editor con 34 unimplemented! para acceder a bus y trazas (ISP y sustituibilidad). Reducir la dependencia del evaluador a entrega de actuadores y registro de activación.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La dependencia del evaluador se reduce a entrega de actuadores y registro de activación, adaptando sesión actual y Player.
- [x] #2 Mismo impulso y evento en ambos adaptadores y ningún método ficticio (unimplemented!) en el adaptador de producción.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Puerto del Player reducido a ActuatorDeliveryPort + registro de activación en ports_bridge.rs; los 34 unimplemented! del puerto de editor desaparecen del adaptador de producción (grep = 0). Evidencia: suite del bin play-window -> 40 passed reverificada, con mismo impulso/evento en ambos adaptadores. Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
