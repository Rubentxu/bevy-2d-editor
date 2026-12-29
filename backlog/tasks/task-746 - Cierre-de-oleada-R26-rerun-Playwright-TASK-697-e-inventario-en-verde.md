---
id: TASK-746
title: 'Cierre de oleada R26: rerun Playwright TASK-697 e inventario en verde'
status: Done
assignee: []
created_date: '2026-12-29T00:15:07Z'
updated_date: '2026-12-29T00:30:51Z'
labels:
  - r26
  - cierre
dependencies: []
priority: high
ordinal: 746000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora de cierre de la oleada R26. TASK-697 quedó abierta porque su recorrido Playwright real fue NOT_RUN dos veces por contenido del árbol compartido en movimiento (timeout engine-ready y Vite transformando useSceneHandlers.ts a media edición de TASK-720). Con la cadena frontend (720/729/733/737) ya integrada, se re-ejecuta con árbol estable. Además: pinchar el huérfano frontend/src/services/override-revert-undo.test.ts (deriva TASK-699) en el inventario, migrar playwright.task697.config.ts a la factory frontend/playwright.factory.ts (TASK-726), reconciliar rustIgnoredUnwired 24>22 con el inventario documentado de TASK-736 sin ocultar la deriva, y re-medir las baselines de TASK-736 (ESLint/Clippy) sobre HEAD.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Playwright de TASK-697 (specs task138/task444, config playwright.task697 puerto 53197 o su equivalente factory) ejecutado con PASS real o FAIL diagnosticado; si PASS, cerrar TASK-697 con la evidencia.
- [x] #2 inventory.test.mjs completo en verde: huérfano override-revert-undo pineado, task697 config vía factory, rustIgnoredUnwired reconciliado con evidencia (no bump silencioso).
- [x] #3 Baselines TASK-736 re-medidas sobre HEAD y actualizadas si hay deriva, con tests de ratchet en verde.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; integrada como d965311 (candidato 074fa31 de worktree aislado vía índice temporal) y re-validada por el supervisor sobre el HEAD final post-TASK-744: inventory.test.mjs 126/126 PASS. (1) Playwright TASK-697 PASS real independiente en worktree limpio (2 passed, task138+task444, puerto 53197, config ya migrada); TASK-697 ya figuraba Done por la otra sesión — esta es confirmación independiente. (2) Huérfano override-revert-undo (TASK-699) pinchado en quick: proof PASS 31 aserciones. (3) playwright.task697.config.ts sobre definePlaywrightConfig conservando puerto/proyecto. (4) rustIgnoredUnwired 24 reconciliado 24/24 contra el inventario TASK-736 (diffInventory limpio; los 2 nuevos son benches de 734/738); baseline a 24 con método documentado, sin bump silencioso. (5) Baselines TASK-736 re-medidas: ESLint 303 (283+20), Clippy native 1619/wasm 422/no-bevy 339, ratchets 11/11. NOT_RUN: baterías PipelineK completas (verificación incremental); prettier sucio preexistente en HEAD no reformateado.
<!-- SECTION:FINAL_SUMMARY:END -->
