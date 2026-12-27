---
id: TASK-591
title: >-
  wasm32: player_presentation importa doctor::game_plan (cfg not-wasm) y rompe
  editor-bevy --lib
status: Done
assignee: []
created_date: '2026-12-27T16:05:18Z'
updated_date: '2026-12-27T21:07:43Z'
labels: []
dependencies: []
priority: high
ordinal: 591000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Regresión de TASK-584 detectada en TASK-583: crates/editor-bevy/src/player_presentation.rs importa tipos de doctor::game_plan, módulo cfg(not(target_arch=wasm32)) en editor-application; cargo check --target wasm32-unknown-unknown -p editor-bevy --lib falla con 1 error. editor-wasm (build de producción frontend) compila limpio hoy, pero cualquier consumidor wasm32 de editor-bevy --lib queda roto. Fix mínimo: cfg-gatear el diagnóstico en wasm o mover PlanDiagnostic a un módulo disponible en wasm, sin cambiar la API nativa ni los tests de TASK-584 (15/15).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 cargo check --target wasm32-unknown-unknown -p editor-bevy --lib sin errores
- [x] #2 Tests nativos player_presentation 15/15 siguen verdes y diagnósticos nativos intactos
- [x] #3 cargo check --target wasm32-unknown-unknown -p editor-wasm sigue limpio
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-27T21:07:43Z

---

Reconciliación TASK-608 (2026-12-27): casillas marcadas = rerun de cierre declarado + commit ancestro + artefacto en HEAD; re-verificación en la revisión actual NOT_RUN.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Espejo local campo a campo de PlanDiagnostic/Kind/Severity bajo cfg(wasm32) en player_presentation.rs (+101, sin borrados); import canónico intacto en nativo tras cfg(not(wasm32)). Verificado supervisor: cargo check wasm32 -p editor-bevy --lib Finished sin errores; worker: tests nativos 15/15 y editor-wasm limpio. Commit 8ba0a83.
<!-- SECTION:FINAL_SUMMARY:END -->
