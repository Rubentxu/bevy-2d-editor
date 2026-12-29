---
id: TASK-796
title: Operar niveles desde WebMCP en la sesión gráfica correcta
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:06Z'
updated_date: '2026-12-29T19:29:45Z'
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
ordinal: 796000
workflow_history:
  - at: '2026-12-29T10:46:07Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La familia figura en el inventario general y MCP, pero falta en el catálogo WebMCP generado. Acotar el primer recorrido a asset.open, asset.create_tile_layer, asset.paint_tile y asset.erase_tile.

Reutilizar TASK-564, TASK-731, TASK-196, TASK-508. Punto de entrada en frontend/src/services/webmcp-adapter.ts.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El recorrido funciona con el navegador real y el adaptador registrado por la aplicación. Pintar en B con A abierto antes. Comprobar la celda tras reabrir y que A no cambia.
- [ ] #2 Confrontar efecto y error tipado con GUI y MCP desde la misma entrada inicial. Derivar nombres del inventario Rust y verificar coherencia con el generador.
- [ ] #3 Probar permiso insuficiente, cambio de sesión y revisión caducada. Ninguna afecta al documento. Una operación restante sin ejecutar se identifica por canal.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T13:45:56Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 3; worktree aislado /var/tmp/mcode-796; no duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 1a03e823d73f tree d095e8ab4a6c; closed via scripts/backlog-close.mjs 2026-12-29. Integrada en main 1a03e82 (feat rebased a339a9c sobre 38ad52e sin conflictos + fix calidad 1a03e82 let-chain wasm_tile y re-medida estructural support/mod.rs 37o includer): herramientas WebMCP asset.open/create_tile_layer/paint_tile/erase_tile sobre la sesion grafica con CAS de revision y errores tipados (wasm_tile level_studio_*, engine-bridge, EditorGateway, proyeccion compartida AssetCommandPublicError), inventario/passport con superficie WebMcp en editor-protocol, catalogo/adapter WebMCP y spec real webmcp-real-session. Evidencia sobre el arbol rebasado: Playwright focal task796 1/1 navegador real (CHROME_151_PATH=chromium-1260 CfT161, sustitucion ya declarada en TASK-794; descubrimiento CDP de 4 tools, pintar en B con A abierto y CAS, persistencia tras reabrir, A intacto, guards sesion/revision sin mutar) con WASM reconstruido en target propio /var; Rust capability_inventory 4 + capability_passport 8 PASS, tile_level_lane_guards 4/4, authoring_cli 7/7; tsc 0; node-proofs quick PASS; inventory.test 126 PASS; budget PASS; clippy-ratchet nativo/wasm/no-bevy OK. Recibos frescos para este HEAD+arbol: quick SUCCESS (4 checks) y contracts SUCCESS (19 checks; NOT_RUN declarados OpenSandbox provider 0/16, 85 ignored manual/full, gate full diferido). Limites: required_permission WebMCP advisory (enforcement real en editor-mcp-server --read-only).
<!-- SECTION:FINAL_SUMMARY:END -->
