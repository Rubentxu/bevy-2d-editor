---
id: TASK-802
title: Ejecutar un caso de traducciones mediante una operación Rust verificable
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:08Z'
updated_date: '2026-12-31T20:29:00Z'
labels:
  - estudios-2d
  - agentes
  - agent-first
dependencies: []
references:
  - crates/editor-application/src/localization_service.rs
  - crates/editor-protocol/src/inventory.rs
  - crates/editor-protocol/tests/capability_passport.rs
priority: medium
ordinal: 802000
workflow_history:
  - at: '2026-12-29T10:46:08Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Falta una garantía común de extremo a extremo para validar y aplicar un lote bilingüe con variables. Aprovechar las órdenes, generadores o lotes existentes antes de añadir identificadores.

Reutilizar TASK-227, TASK-238, TASK-625. Punto de entrada en crates/editor-application/src/localization_service.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Un consumidor Rust puede validar y aplicar un lote bilingüe con variables sin conducir la GUI. Descubrimiento describe entrada, efecto, permisos y restricciones. Una solicitud de dominio por lote y una lectura bastan en la ruta normal.
- [x] #2 Con el mismo caso comparar claves, variables y fallback entre servicio Rust, CLI, servidor SDK, MCP y Code Mode. En WebMCP verificar la sesión compatible o la entrega al host cuando requiere archivos. Acreditar por separado cada canal aplicable.
- [x] #3 Repetir con entrada inválida, revisión caducada cuando proceda y permisos insuficientes. Sin escrituras parciales ni nuevas capacidades de filesystem en navegador. Rechazos equivalentes y lectura posterior independiente.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-31T07:15:14Z

---

Claim mcode-goal in worktree /var/tmp/mcode-802 branch mcode/task-802 from origin/main 97fe0df; implementing AC1-3 (bilingual batch with variables, multi-channel comparison, equivalent rejections) in Rust domain; no push/close by implementer.

---

created: 2026-12-31T07:46:54Z

---

Implementation evidence (branch mcode/task-802, base origin/main 97fe0df): claim 14fdbbd; feat 1756094 (localization-apply-batch verb over LocalizationService::import_batch_idempotent + CliError::Localization family, MCP generic op localization.apply_batch, passport/inventory 131->132, capabilities.json golden regenerated once, frontend capability-catalog + parity matrix regenerated); tests 73d5825. Focal verification (bld, CARGO_TARGET_DIR=$PWD/target, TMPDIR=/var/tmp/mcode-802-tmpdir): localization_case_802 5 passed (Rust service, CLI binary, SDK persistent server, MCP stdio + --read-only permission_denied, Code Mode --plan execution + allowlist denial; canonical texts/variables/fallback probes equal per channel with independent posterior catalog read; invalid_input/scope_mismatch/revision_conflict equivalent CLI==MCP with byte-identical catalogs); scene_cli 8 passed (editor-cli pin 78->79); capability_passport+inventory 11 passed; semantic-cohort localization_service 8 passed; editor-mcp-server catalog tests 7 passed; capability_channels_793 4, mcp_stdio 16, sdk_persistent_server 5, code_mode data_plan subset 8 passed. Real OpenSandbox smoke (--program lane, provider 127.0.0.1:18089 healthy): JS mcp.call localization.apply_batch completed (outcome completed, mcp_calls 1, touched 2 revision 1), posterior catalog byte-identical to CLI channel output (cmp equal). NOT_RUN: WebMCP browser CDP (no Chromium; host delivery asserted in tests), DSL dispatch (does not exist), frontend capability-consultation node test (no node_modules in worktree; catalog regenerated from golden by script and stable on rerun), clippy (pre-existing editor-model deny error on this toolchain blocks before touched files), PipelineK gates (out of implementer scope per delegation). No push/merge/close by implementer.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 982d6f6dc5ab tree 7384a90d0b8c; closed via scripts/backlog-close.mjs 2026-12-31. Integrated on origin/main 8d0fd3e as 982d6f6 (tree 7384a90d...): gates quick PASS + contracts PASS (attempt 3, RUST_TEST_THREADS=1 after lane timing flake; clippy debt fixed in 982d6f6), real OpenSandbox lane 16/16 inside contracts; pin union measured with fresh editor-scene-cli: passport 137, editor-cli 84 (six season ops in GENERIC_OPS, 74 total); focal rerun on united tree: localization_case_802 5/5, scene_cli 8/8, passport 12/12 + inventory 4/4, semantic-cohort localization_service 8/8, MCP catalog 7/7, capability_channels_793 4/4, mcp_stdio 18/18, sdk_persistent_server 7/7, code_mode data_plan 10/10; real provider smoke --program --allow-external-write PASS (execution 846d1541c1404c5b8159f4dcb8976b89, mcp_calls 1, touched 2 revision 1, posterior catalog byte-identical to CLI channel via cmp). Limits: WebMCP host-delivery NOT_RUN (no browser FS; passport declares no WebMcp surface), DSL NOT_RUN (no dispatch). Receipts quick+contracts valid for HEAD 982d6f6+tree 7384a90d at close time.
<!-- SECTION:FINAL_SUMMARY:END -->
