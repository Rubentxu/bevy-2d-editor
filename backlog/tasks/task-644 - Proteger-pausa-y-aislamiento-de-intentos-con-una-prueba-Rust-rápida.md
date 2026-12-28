---
id: TASK-644
title: Proteger pausa y aislamiento de intentos con una prueba Rust rápida
status: To Do
assignee: []
created_date: '2026-12-28T09:35:10Z'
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
- [ ] #1 Una orden de prueba documentada ejecuta los casos Rust en modo headless. Un paso pausado explícito avanza una vez y el nuevo intento parte de la escena inicial.
- [ ] #2 Un avance normal en pausa y una orden a la sesión cerrada se rechazan. La segunda sesión conserva revisión, inputs y tick.
<!-- AC:END -->
