---
id: TASK-770
title: Editar la topología de Mundo a ventana completa
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:58Z'
updated_date: '2026-12-29T23:58:47Z'
labels:
  - estudios-2d
  - mundo
  - agent-first
dependencies:
  - TASK-757
references:
  - frontend/src/components/WorldWorkspace.tsx
  - frontend/src/hooks/useWorldWorkspace.ts
priority: high
ordinal: 770000
workflow_history:
  - at: '2026-12-29T10:45:59Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Los paneles de entidad restan espacio a los niveles y dificultan leer enlaces y referencias rotas.

Reutilizar TASK-83, TASK-450, TASK-160. Punto de entrada en frontend/src/components/WorldWorkspace.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Mostrar minimapa, políticas de disposición y enlaces dirigidos. Editar dos niveles, guardar, abrir uno por referencia y regresar conservando encuadre.
- [ ] #2 Comparar topología serializada con la obtenida por el servicio Rust. Una arista de edición no se presenta como transición jugable comprobada.
- [ ] #3 Eliminar el destino en otra revisión y comprobar aviso y conservación de cambios. Cancelar la salida impide la pérdida de datos.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T21:29:58Z

---

Reserved by mcode-goal on branch mcode/task-770 (worktree /var/tmp/mcode-770) for implementation; no push.

---

created: 2026-12-29T22:00:28Z

---

Worker evidence (branch mcode/task-770, no push): claim f2eb701, feat 6afb6ee, budget 054b0dc. AC1 fullscreen docks + minimap/policies/directed edge + save/open-by-reference/return framing covered by frontend/tests/task770-world-fullscreen.spec.ts (focal playwright.task770.config.ts port 53770; wired in full w800). AC2 Rust contrast test_serialized_topology_matches_rust_service_topology in world_validation.rs + UI data-edge/data-verified-playable=false + edit-edge note. AC3: validate_world_topology merges session asset catalog (merge_validation_catalog + 3 unit tests), gateway normalizes snake_case wire codes/severities, delete persists in project.json (asset_state honors operation); spec covers clean baseline -> delete destination -> MissingLevelRef warning, unsaved edit preserved, dirty Back Cancel stays, Save + reload persists. Measured: Rust world_ 28 passed; task770 2 passed (37.4s) with dev WASM rebuilt from this tree; task757 regression 2 passed (editor-scene-cli built from this tree via EDITOR_SCENE_CLI); task450 1 passed; tsc clean; prettier clean; eslint 8 pre-existing unused-var errors on touched files, 0 new; budget --check PASS; inventory.test 126/126. Limits NOT_RUN: PipelineK/workspace gates (by delegation), compact dock layout, floating panels in World mode. Integration risks: playwright.full.config.ts + inventory pins overlap TASK-761/767 (re-measure union/counts at merge); baseline commit field left stale per TASK-759 precedent.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD eec869957d71 tree 2fd71153552a; closed via scripts/backlog-close.mjs 2026-12-29. Integrated TASK-770 rebased over origin/main e1674df: dev WASM rebuilt in worktree + editor-scene-cli built from this tree; focal task770 2 passed (41.5s), TASK-757 regression 2 passed (34.3s), Rust editor-bevy --lib world_ 28 passed, budget --check PASS (specs 297/297, configs 102), inventory.test.mjs 126/126 (full union measured 206); PipelineK gates at HEAD eec869957d718c7ed0a8395311a303aab3accf2e tree 2fd71153552a9d39d21e5fb7924a97791563d0c4722c9e854374099d86b1ed1d: quick SUCCESS + contracts SUCCESS (clippy 0 new after eec8699; opensandbox-provider-tests NOT_RUN 0/16, TASK189_TEST_OPENSANDBOX_URL not set); pushed ff e1674df..eec8699 HEAD:main.
<!-- SECTION:FINAL_SUMMARY:END -->
