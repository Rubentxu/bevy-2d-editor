---
id: TASK-598
title: Abrir la campaña de LUMI al iniciar el juego distribuido
status: Done
assignee: []
created_date: '2026-12-27T20:13:37Z'
updated_date: '2026-12-27T21:17:01Z'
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

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
El paquete de campaña arranca su catálogo sin runner externo: nuevo LaunchMode en game_build.rs (lanzador con --campaign <catálogo>, --from solo si el plan eligió nivel distinto de la entrada, scripts/<nivel>.win.txt admitidos junto al catálogo, campo aditivo campaign en BUILD-INFO sin tocar el significado de start_scene, catálogo ambiguo → ambiguous_campaign bloqueante, escena explícita fuera del catálogo conserva --scene) y arranque en play-window sin progreso en la entrada declarada (R vuelve al inicio elegido). Incluye el brazo LoseFall=>1 encargado desde TASK-616. Evidencia: paquete real desde dir ajeno con ./lumi-gravedad --headless → CAMPAIGN_COMPLETE 8/8; derrota en nivel-5 (4/8) y reanudación que abre en nivel-5; --start-scene nivel-3 abre en nivel-3 conservando el guardado 8/8. Verificado supervisor: game_build 23/23 (un primer fallo Text file busy por carrera entre procesos paralelos, verde aislado), play-window 22/22. Commit 403893c. NOT_RUN: partida gráfica humana en ventana (sucesora TASK-638), gates PipelineK.
<!-- SECTION:FINAL_SUMMARY:END -->
