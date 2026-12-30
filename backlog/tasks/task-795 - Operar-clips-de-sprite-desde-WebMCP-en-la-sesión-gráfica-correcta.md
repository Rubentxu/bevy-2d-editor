---
id: TASK-795
title: Operar clips de sprite desde WebMCP en la sesión gráfica correcta
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:06Z'
updated_date: '2026-12-30T10:55:07Z'
labels:
  - estudios-2d
  - webmcp
  - agent-first
dependencies: []
references:
  - frontend/src/services/webmcp-adapter.ts
  - frontend/tests/webmcp-real-session.spec.ts
  - scripts/generate-webmcp-catalog.py
  - crates/editor-protocol/src/inventory.rs
  - crates/editor-protocol/tests/capability_passport.rs
priority: high
ordinal: 795000
workflow_history:
  - at: '2026-12-29T10:46:06Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La familia figura en el inventario general y MCP, pero falta en el catálogo WebMCP generado. Acotar el primer recorrido a anim.clip_list, anim.clip_upsert, anim.assign y anim.marker_add.

Reutilizar TASK-193, TASK-730, TASK-196, TASK-508. Punto de entrada en frontend/src/services/webmcp-adapter.ts.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El recorrido funciona con el navegador real y el adaptador registrado por la aplicación. Renombrar el clip compartido y comprobar marcadores y asignaciones después de recargar.
- [ ] #2 Confrontar efecto y error tipado con GUI y MCP desde la misma entrada inicial. Derivar nombres del inventario Rust y verificar coherencia con el generador.
- [ ] #3 Probar permiso insuficiente, cambio de sesión y revisión caducada. Ninguna afecta al documento. Una operación restante sin ejecutar se identifica por canal.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T03:12:35Z

---

Reserved by mcode-goal on branch mcode/task-795 (worktree /var/tmp/mcode-795) from origin/main 9a2f53c. Sister lane to TASK-796: anim.clip_list/clip_upsert/assign/marker_add over the graphic session.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 35615a980703 tree fbbcd0b8b36c; closed via scripts/backlog-close.mjs 2026-12-30. TASK-795 integrated ff 6d0fb71..35615a9: clean rebase + capability-catalog regeneration (35615a9, web-mcp surfaces on 4 anim entries); re-verified on rebased tree: editor-protocol 12+4+11+1, anim_clip_lane_guards 4, logic_animation_cli 5, animation_clip 30; node-proofs quick PASS (webmcp-adapter 597 assertions, 43 tools registered, 38 catalog-derived; capability-consultation 2267/131); budget --check PASS (rust 252, configs 110, orphans 0), inventory.test.mjs 126 pass; WASM dev rebuilt with local target + real-session focal spec 1 passed (18.6s) on CfT 161 via CHROME_151_PATH declared substitution, fresh WASM; receipts quick+contracts SUCCESS head=35615a9 tree=fbbcd0b8 (contracts with local CARGO_TARGET_DIR due shared-target E0460 doctest poisoning; NOT_RUN opensandbox-provider-tests 0/16, TASK189_TEST_OPENSANDBOX_URL unset). AC1 real-browser rename/marker/assign/reload, AC2 Rust-inventory-derived names + generator coherence + native/GUI/MCP contrast, AC3 permission/session/stale-revision refusals without mutation: re-proven this round on integrated tree. NOT_RUN: live round-trip vs stdio MCP server in browser (native tests + identical Rust typed messages).
<!-- SECTION:FINAL_SUMMARY:END -->
