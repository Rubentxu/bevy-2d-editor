---
id: TASK-794
title: Operar rig desde WebMCP en la sesión gráfica correcta
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:06Z'
updated_date: '2026-12-29T13:28:11Z'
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
ordinal: 794000
workflow_history:
  - at: '2026-12-29T10:46:06Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La familia figura en el inventario general y MCP, pero falta en el catálogo WebMCP generado. Acotar el primer recorrido a rig.get, rig.set_instance_bone_rotation y rig.edit_clip_rotation_key.

Reutilizar TASK-238, TASK-351, TASK-196, TASK-508. Punto de entrada en frontend/src/services/webmcp-adapter.ts.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El recorrido funciona con el navegador real y el adaptador registrado por la aplicación. Dos instancias y una clave de chest. Usar la revisión de rig y comprobar que la otra instancia queda intacta.
- [x] #2 Confrontar efecto y error tipado con GUI y MCP desde la misma entrada inicial. Derivar nombres del inventario Rust y verificar coherencia con el generador.
- [x] #3 Probar permiso insuficiente, cambio de sesión y revisión caducada. Ninguna afecta al documento. Una operación restante sin ejecutar se identifica por canal.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre TASK-794 (goal tg_lm5nlsvtramy8ngr3b). Integrada en main 617e37f (feat(webmcp): bit-exact rig tools over the graphic session with shared golden (TASK-794)): trig bit-exacto entre targets con crate libm y det_math.rs en editor-model (geometry/composition/rig/rig_ik/rig_motion), inventario/passport de rig en editor-protocol (inventory.rs, capabilities.json, capability_passport.rs), test de paridad rig_parity + fixture rig-webmcp-golden.json, catálogo/adaptador WebMCP (webmcp-catalog.ts, webmcp-adapter.ts, EditorGateway.ts, webmcp-adapter.test.ts), spec webmcp-real-session.spec.ts, config focal playwright.task794.config.ts, generador de matriz de paridad y docs/agentic-parity-matrix.md. Evidencia (verificador independiente sobre árbol 071634a): editor-model lib 805 passed/1 ignored; editor-protocol capability_passport 8 + wire_contract 1 passed; rig_parity 3 passed tras relinkear editor-mcp-server (14 ejecuciones consecutivas en verde); Playwright webmcp-real-session con navegador real -> 1 passed (7.2s y 7.0s en repeticiones; primer intento con timeout de topbar bajo carga concurrente, no reproducible); tsc 0; node-proofs quick PASS (WEBMCP NODE PROOF 479 assertions); editor-bevy/application targets afectados verificados por worker (processor 56, mcp-server 10, scene_cli/authoring_cli/mcp_stdio etc.). Límites declarados: CHROME_151_PATH apunta a Chrome for Testing 161 (chromium-1260); required_permission de WebMCP es advisory (enforcement real solo en editor-mcp-server --read-only); NOT_RUN PipelineK T4 y cargo clippy; aviso de binario stale en CARGO_TARGET_DIR compartido para rig_parity.
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T11:59:48Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 1 de ejecucion del backlog importado; worktree aislado /var/tmp/mcode-794; no duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Trig determinista cross-target (libm) y familia rig operativa por WebMCP en la sesión gráfica con golden compartido y paridad Rust/MCP/GUI; integrado 617e37f, verificador PASS.
<!-- SECTION:FINAL_SUMMARY:END -->
