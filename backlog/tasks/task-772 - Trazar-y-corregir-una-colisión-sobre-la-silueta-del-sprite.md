---
id: TASK-772
title: Trazar y corregir una colisión sobre la silueta del sprite
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:59Z'
updated_date: '2026-12-30T00:56:01Z'
labels:
  - estudios-2d
  - física
  - agent-first
dependencies:
  - TASK-758
references:
  - crates/editor-model/src/physics.rs
  - crates/editor-bevy/tests/physics_studio_command.rs
priority: high
ordinal: 772000
workflow_history:
  - at: '2026-12-29T10:45:59Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El modelo de geometría y la orden reversible carecen de un espacio de autoría visual dedicado.

Reutilizar TASK-223. Punto de entrada en crates/editor-model/src/physics.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Abrir Colisiones a ventana completa desde un sprite asimétrico. Superponer contorno, simplificación y piezas convexas. Mover un vértice, recalcular y deshacer como una operación.
- [ ] #2 Contrastar SetPhysicsStudioState y su ruta agéntica sobre la misma revisión. Comparar geometría, is_stale y bake_hash. Convertir Y solo una vez.
- [ ] #3 Una forma no válida conserva el último resultado válido y explica el vértice. Al reabrir coinciden pivote, escala y piezas. Excluir simulación de cuerpos rígidos.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T22:01:18Z

---

Reserva mcode-goal en rama mcode/task-772 (worktree /var/tmp/mcode-772, base origin/main). Alcance: AC1-3 Colisiones a ventana completa sobre la silueta; paridad SetPhysicsStudioState/agéntica con Y una sola vez; forma inválida conserva último válido. Dominio Rust PhysicsStudio existente; sin simulación de cuerpos rígidos.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD cc5eaadba0f9 tree 6ae3b45965e8; closed via scripts/backlog-close.mjs 2026-12-30. TASK-772 rebased on origin/main af0fabe05d2 (HEAD cc5eaadba0f9b1eaf41cecedded9a6ed4e59fe4b pushed ff to main): measured inventory specs 298/298 rust 249 configs 103/87 unreferenced, full union 207, budget --check PASS, inventory.test.mjs 126/126; Rust focals on rebased tree physics_authoring 40 passed, physics_cli 1 passed, physics_studio_command 3 passed (physics_cli re-passed after clippy enum rename); Playwright focal task772-physics-studio 1 passed with fresh dev WASM rebuilt on final tree; editor-scene-cli built from this tree; quick+contracts pipelines SUCCESS, receipts minted for HEAD+tree 6ae3b45965e8 (contracts lane NOT_RUN: opensandbox-provider-tests 0/16, TASK189_TEST_OPENSANDBOX_URL unset). AC1 covered by focal spec (full-window trace/overlay/drag-as-one-op/undo), AC2 by physics_cli SetPhysicsStudioState vs CLI parity + physics_studio_command + model overlay tests (Y converts once at GUI/display boundary), AC3 by invalid-drag refusal in model CLI/studio tests + spec last-valid preservation and reopen parity; no rigid-body simulation added.
<!-- SECTION:FINAL_SUMMARY:END -->
