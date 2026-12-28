---
id: TASK-644
title: Proteger pausa y aislamiento de intentos con una prueba Rust rápida
status: Done
assignee: []
created_date: '2026-12-28T09:35:10Z'
updated_date: '2026-12-28T10:25:59Z'
labels:
  - contratos
  - r24
  - r24-13
dependencies: []
priority: high
ordinal: 644000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-13 · La prueba existente contrasta pausa y paso. Falta agrupar los invariantes transversales con los casos de borde de R24 evitando otra campaña completa.
Ampliar la fixture existente con dos sesiones, pausa, paso único, cierre y relanzamiento. Agrupar por filtro las pruebas específicas añadidas con cada corrección, sin duplicarlas ni lanzar navegador.
Antecedentes TASK-627
Base 1245cc5 · crates/editor-bevy/tests/runtime_inspect627.rs:86
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Una orden de prueba documentada ejecuta los casos Rust en modo headless. Un paso pausado explícito avanza una vez y el nuevo intento parte de la escena inicial.
- [x] #2 Un avance normal en pausa y una orden a la sesión cerrada se rechazan. La segunda sesión conserva revisión, inputs y tick.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Fixture runtime_inspect627.rs ampliada con filtro task644: pausa (step/run/tape rechazados), step_once explícito +1 tick, cierre y relanzamiento desde escena inicial, segunda sesión conserva revisión/inputs/tick. Orden: CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-bevy --test runtime_inspect627 -- task644 -> 2 passed + 1 existente (supervisor reverificado). Solo tests, sin producción. Commit 6711647.
<!-- SECTION:FINAL_SUMMARY:END -->
