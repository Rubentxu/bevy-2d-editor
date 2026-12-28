---
id: TASK-649
title: Verificar una sola vez la plantilla de Build Game
status: Done
assignee: []
created_date: '2026-12-28T09:35:57Z'
updated_date: '2026-12-28T10:41:13Z'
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
- [x] #1 Una plantilla local que cuenta invocaciones registra un solo --help por build válido. Se reutiliza el Player sin recompilar.
- [x] #2 Plantillas lentas o incompatibles devuelven un diagnóstico equivalente por ambas entradas, sin proceso pendiente ni paquete parcial.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
probe_template centraliza el sondeo único --help con plazo 10s, hijo en sesión propia y limpieza SIGTERM/SIGKILL; build-game.sh solo localiza/compila. Evidencia: cargo test -p editor-application game_build -> 26+10 passed (supervisor reverificado) + ejercicio real del script del worker (válida 1 invocación y Player reutilizado; impostora/lenta rc=2 mismo diagnóstico, sin procesos pendientes ni paquete parcial). Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
