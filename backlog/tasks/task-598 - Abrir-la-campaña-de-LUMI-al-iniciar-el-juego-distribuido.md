---
id: TASK-598
title: Abrir la campaña de LUMI al iniciar el juego distribuido
status: To Do
assignee: []
created_date: '2026-12-27T20:13:37Z'
labels: []
dependencies: []
priority: high
ordinal: 598000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
L17-01 · Separar inicio por escena de inicio por campaña en el plan. El lanzador actual siempre indica --scene. Conservar la elección al reanudar.
game_plan, game_build y contrato de arranque del Player
Una persona implementa en copia aislada. Otra reproduce el caso de aceptación. Conservar evidencia antes y después.
Antecedentes TASK-580, TASK-583, TASK-586
R17 · game_build.rs 617–624 y play-window.rs 2521–2574. Probar desde otro directorio y con guardado temporal.
Fuente: Bevy-2D-R22-Rust.zip (L17-01), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Abrir el acceso principal del paquete intacto inicia el catálogo y permite siete transiciones y el final 8/8 sin scripts de QA.
- [ ] #2 Tras cerrar en el nivel 5 se continúa en el 5. Una partida nueva respeta el inicio elegido y el guardado anterior queda aislado.
- [ ] #3 Un proyecto sin catálogo y una escena elegida explícitamente conservan su arranque. Un catálogo ambiguo exige elección en el plan.
<!-- AC:END -->
