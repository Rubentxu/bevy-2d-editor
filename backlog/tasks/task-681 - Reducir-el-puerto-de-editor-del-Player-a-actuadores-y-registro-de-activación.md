---
id: TASK-681
title: Reducir el puerto de editor del Player a actuadores y registro de activación
status: To Do
assignee: []
created_date: '2026-12-28T12:41:20Z'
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
- [ ] #1 La dependencia del evaluador se reduce a entrega de actuadores y registro de activación, adaptando sesión actual y Player.
- [ ] #2 Mismo impulso y evento en ambos adaptadores y ningún método ficticio (unimplemented!) en el adaptador de producción.
<!-- AC:END -->
