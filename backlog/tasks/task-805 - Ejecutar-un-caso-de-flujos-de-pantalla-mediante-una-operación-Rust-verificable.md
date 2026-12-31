---
id: TASK-805
title: Ejecutar un caso de flujos de pantalla mediante una operación Rust verificable
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:09Z'
updated_date: '2026-12-31T22:39:40Z'
labels:
  - estudios-2d
  - agentes
  - agent-first
dependencies: []
references:
  - crates/editor-bevy/src/screen_flow.rs
  - crates/editor-protocol/src/inventory.rs
  - crates/editor-protocol/tests/capability_passport.rs
priority: medium
ordinal: 805000
workflow_history:
  - at: '2026-12-29T10:46:09Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Falta una garantía común de extremo a extremo para validar y cambiar una transición de pausa. Aprovechar las órdenes, generadores o lotes existentes antes de añadir identificadores.

Reutilizar TASK-568, TASK-238, TASK-625. Punto de entrada en crates/editor-bevy/src/screen_flow.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un consumidor Rust puede validar y cambiar una transición de pausa sin conducir la GUI. Descubrimiento describe entrada, efecto, permisos y restricciones. Una solicitud de dominio por lote y una lectura bastan en la ruta normal.
- [ ] #2 Con el mismo caso comparar configuración y destino resuelto entre servicio Rust, CLI, servidor SDK, MCP y Code Mode. En WebMCP verificar la sesión compatible o la entrega al host cuando requiere archivos. Acreditar por separado cada canal aplicable.
- [ ] #3 Repetir con entrada inválida, revisión caducada cuando proceda y permisos insuficientes. Sin escrituras parciales ni nuevas capacidades de filesystem en navegador. Rechazos equivalentes y lectura posterior independiente.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-31T08:48:04Z

---

Implementation evidence (branch mcode/task-805, base origin/main 97fe0df; claim b2a2022, refactor aa813a5, verb 2eb9a29, inventory afeceb2, case test cc0f312). AC1: pure screen-flow core (ScreenFlowConfig/validate_config/default_config, TASK-630) now hosted in editor-model::screen_flow and re-exported from editor-bevy::screen_flow (ScreenStack/ScreenPhase stay bevy-side) so the shared scene_cli dispatch can drive it; verb screen-flow-set-transition retargets one declared edge in a config file under --expected-revision (SHA-256 of read bytes, SceneService vocabulary), validates the whole document, writes atomically only on success, reports resolved_phase + new revision. Case: settings/escape pop->pause becomes pop_to_root->playing. AC2 channels (bld rust, CARGO_TARGET_DIR=$PWD/target, TMPDIR=/var/tmp/mcode-805-tmpdir): cargo test -p editor-application --test screen_flow_case_805 = 5/5 PASS (Rust ScreenFlowSession lane, editor-scene-cli binary, editor-sdk-server NDJSON, editor-mcp-server generic op screen_flow.set_transition, editor-code-mode --plan with --allow-tool; each channel independently read back: parse stored config + drive escape/focus/activate/escape resolving [playing]/Playing/None vs seed [playing,pause]/Paused/settings). Discovery PASS: passport contract editor-scene-cli screen-flow-set-transition, external-write/project.external-write, Cli+Sdk+Mcp+CodeMode, evidence pass; capabilities payload agrees. Adjacent: editor-protocol 28/28, editor-bevy --lib 656 pass, editor-model lib 846 pass, scene_cli 8/8, code_mode 14 pass/11 ignored, mcp_stdio 16/16, node-proofs quick PASS incl capability-consultation (2284 assertions, catalog 132 == golden v4). Inventory 131->132 regenerated once (capabilities.json, parity matrix, frontend catalog via generators). AC3 negatives PASS in same file: dangling destination invalid_input/5, unknown edge not_found/3, bad kind invalid_input/5, malformed JSON invalid_input/5, stale sha revision_conflict/4 with expected/actual, MCP codes equal CLI, MCP --read-only permission_denied, session save blocked; seed file byte-identical after every rejection (independent read-back). Code Mode --plan denied without --allow-tool (denied_calls=1, unchanged), executes with it. WebMCP: no WebMcp surface, derived tool absent, capability_absence NotOnSurface, channel_view NotRun; real-browser CDP NOT_RUN (no Chromium), DSL NOT_RUN. Provider lane NOT_RUN on this revision: editor-code-mode --program with real OpenSandbox (127.0.0.1:18089 healthy) failed twice at sandbox creation (setup_error, read status os error 11 EAGAIN under load ~15-24, mcp_calls=0, project file untouched seed); never counted as success; credited Code Mode channel is the committed --plan lane, provider lane stays with the ignored provider tests. Limits: one edge per request by design (session set_transition semantics); pop_to_root destination phase reported for the declared target. Integration risks: passport pin 131->132 and scene_cli served pin 78->79 and editor-protocol lib.rs CapabilityAbsence re-export duplicate sibling hunks (798/799/800/801/802/803) — union on rebase and regenerate goldens once; screen_flow move touches editor-bevy/screen_flow.rs + lib re-export surface (names preserved).

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD db01ffa32d8d tree 2a9f6cec5064; closed via scripts/backlog-close.mjs 2026-12-31. Integrated onto origin/main 93a1bf4 (rebase; clippy fix db01ffa). Pins measured with fresh editor-bevy binaries: passport 139, editor-cli 86; golden+TS catalog+parity matrix regenerated once on united tree (139); GENERIC_OPS eight season ops; capability_absence re-export unique. Focal rerun on united tree: screen_flow_case_805 5/5, editor-protocol 29/29, editor-bevy --lib 656 pass/1 ignored (screen_flow filter 11/11), editor-model --lib 849 pass/1 ignored, scene_cli 8/8, code_mode 16 pass/11 ignored, mcp_stdio 18/18, node-proofs quick PASS (consultation 2403 assertions, catalog 139==golden). Provider --program smoke REAL PASS on united tree (sandbox completed, mcp_calls=1, settings/escape pop_to_root->playing rev 749be766, read-back mutated, /sandboxes empty), substituting implementer NOT_RUN (EAGAIN under load). Gates: quick PASS + contracts PASS (1st contracts attempt failed own clippy debt, fixed, stale stamp retired, full rerun PASS) both receipts HEAD db01ffa tree 2a9f6cec; contracts receipt includes REAL opensandbox-provider-tests 16/16 (no notRun). Limits: WebMCP host-delivery NOT_RUN (no WebMcp surface by design), CDP NOT_RUN (no Chromium), DSL NOT_RUN.
<!-- SECTION:FINAL_SUMMARY:END -->
