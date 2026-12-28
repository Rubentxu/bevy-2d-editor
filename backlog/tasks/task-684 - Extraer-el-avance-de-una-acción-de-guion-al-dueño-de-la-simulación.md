---
id: TASK-684
title: Extraer el avance de una acción de guion al dueño de la simulación
status: To Do
assignee: []
created_date: '2026-12-28T12:41:54Z'
labels:
  - play-script
  - r25
  - r25-14
dependencies: []
priority: medium
ordinal: 684000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-14 · crates/editor-bevy/src/bin/play-scene.rs:392 y play-window.rs:2928 repiten 44 líneas del bucle de guion; el parser ya se comparte (TASK-659). Extraer el avance de una acción al dueño de la simulación.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El avance de una acción se extrae al dueño de la simulación, con token y paso físico como tipos distintos.
- [ ] #2 Se conservan reinicio tras terminal, salto de un solo flanco, cadencias 10/60 Hz y salida textual histórica.
<!-- AC:END -->
