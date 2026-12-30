---
id: TASK-797
title: Operar grafos desde WebMCP en la sesión gráfica correcta
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:07Z'
updated_date: '2026-12-30T12:13:39Z'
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
ordinal: 797000
workflow_history:
  - at: '2026-12-29T10:46:07Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La familia figura en el inventario general y MCP, pero falta en el catálogo WebMCP generado. Acotar el primer recorrido a logic.open, logic.apply_command, logic.validate y logic.bind.

Reutilizar TASK-595, TASK-615, TASK-196, TASK-508. Punto de entrada en frontend/src/services/webmcp-adapter.ts.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El recorrido funciona con el navegador real y el adaptador registrado por la aplicación. Una regla vinculada modifica solo al actor esperado en el tick fijado.
- [ ] #2 Confrontar efecto y error tipado con GUI y MCP desde la misma entrada inicial. Derivar nombres del inventario Rust y verificar coherencia con el generador.
- [ ] #3 Probar permiso insuficiente, cambio de sesión y revisión caducada. Ninguna afecta al documento. Una operación restante sin ejecutar se identifica por canal.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 489b1e92d3af tree b4b8175986d4; closed via scripts/backlog-close.mjs 2026-12-30. Rebased on origin/main 18a1b1e + regenerated golden/webmcp+capability catalogs/parity (+prettier webmcp-catalog); counts measured on inventory(): 42 derived WebMCP tools, 47 registered (42+5 build). Re-verified on rebased tree: protocol 12+4+11+1, logic_lane_guards 4/4, logic_operation_log 40/40, logic_animation_cli 5/5, anim_clip_lane_guards 4/4, node-proofs quick WEBMCP PASS 668 assertions, budget/inventory green; WASM rebuilt local target /var/tmp/mcode-797/target; real-session focal spec PASS 1/1 (task797, CfT 161 via CHROME_151_PATH=chromium-1260) and task795 focal PASS 1/1. Gates: bld rust pipelinek quick+contracts SUCCESS head=489b1e92d3af tree=b4b8175986d4 (opensandbox NOT_RUN 0/16). Pushed ff HEAD:main=489b1e9.
<!-- SECTION:FINAL_SUMMARY:END -->
