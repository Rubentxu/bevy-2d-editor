---
id: TASK-649
title: Verificar una sola vez la plantilla de Build Game
status: To Do
assignee: []
created_date: '2026-12-28T09:35:57Z'
labels:
  - build
  - r24
  - r24-07
dependencies: []
priority: high
ordinal: 649000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-07 · scripts/build-game.sh:56 duplica el sondeo de Rust con timeout opcional. La llamada de Rust en la línea 905 carece de plazo.
Centralizar en probe_template la comprobación previa con plazo de 10 s y limpieza del proceso. Dejar al script localizar o compilar y preservar el diagnóstico temprano en CLI y GUI.
Antecedentes TASK-607
Base 1245cc5 · crates/editor-application/src/doctor/game_build.rs:266
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Una plantilla local que cuenta invocaciones registra un solo --help por build válido. Se reutiliza el Player sin recompilar.
- [ ] #2 Plantillas lentas o incompatibles devuelven un diagnóstico equivalente por ambas entradas, sin proceso pendiente ni paquete parcial.
<!-- AC:END -->
