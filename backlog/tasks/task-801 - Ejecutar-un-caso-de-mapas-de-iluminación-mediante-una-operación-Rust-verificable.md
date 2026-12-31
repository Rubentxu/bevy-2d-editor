---
id: TASK-801
title: >-
  Ejecutar un caso de mapas de iluminación mediante una operación Rust
  verificable
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:08Z'
updated_date: '2026-12-31T16:14:52Z'
labels:
  - estudios-2d
  - agentes
  - agent-first
dependencies: []
references:
  - crates/editor-model/src/sprite_illuminator.rs
  - crates/editor-application/src/scene_cli/atlas_sprite.rs
  - crates/editor-protocol/src/inventory.rs
  - crates/editor-protocol/tests/capability_passport.rs
priority: medium
ordinal: 801000
workflow_history:
  - at: '2026-12-29T10:46:08Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Falta una garantía común de extremo a extremo para procesar un relieve asimétrico con parámetros explícitos. Aprovechar las órdenes, generadores o lotes existentes antes de añadir identificadores.

Reutilizar TASK-224, TASK-238, TASK-625. Punto de entrada en crates/editor-model/src/sprite_illuminator.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un consumidor Rust puede procesar un relieve asimétrico con parámetros explícitos sin conducir la GUI. Descubrimiento describe entrada, efecto, permisos y restricciones. Una solicitud de dominio por lote y una lectura bastan en la ruta normal.
- [ ] #2 Con el mismo caso comparar canales y orientación de normales entre servicio Rust, CLI, servidor SDK, MCP y Code Mode. En WebMCP verificar la sesión compatible o la entrega al host cuando requiere archivos. Acreditar por separado cada canal aplicable.
- [ ] #3 Repetir con entrada inválida, revisión caducada cuando proceda y permisos insuficientes. Sin escrituras parciales ni nuevas capacidades de filesystem en navegador. Rechazos equivalentes y lectura posterior independiente.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-31T07:14:20Z

---

Implementation evidence (branch mcode/task-801, not pushed): invented illuminator.pack_set (132) over existing illuminator-pack-set batch (TASK-224 pack_illuminated_set_directory + TASK-774 generate_illuminated_maps), ExternalWrite/project.external-write, surfaces CLI/SDK/MCP/CodeMode, no WebMcp (host files). AC1: Rust consumer batches two asymmetric ramps (ramp_x grows +x, ramp_y grows +y) with explicit NormalParams strength 3.0/Sobel/OpenGL/luminance_times_alpha via one library request + one plan/normal-sheet read; passport + real capabilities discovery name entry point, effect, permission, surfaces (illuminator_case_801.rs rust_service_cli_and_model_agree_on_the_case PASS). AC2 per channel with posterior read (plan.json validate + normal crop at shared rect == generate_illuminated_maps oracle + centre orientation R<128 for ramp_x, G>128 for ramp_y): Rust service PASS, CLI PASS, SDK server PASS, MCP generic op PASS, Code Mode data-plan execution PASS + allowlist discovery boundary (provider_unavailable asserted, never success); manual OpenSandbox provider smoke (env loaded, mcp.call) completed mcp_calls=1 with byte-equal normal sheet and equal fingerprint 260e73b8... vs CLI (scratch /var/tmp/mcode-801-tmpdir/provider801, not credited by committed test). WebMCP: host delivery declared (no surface/tool, NotOnSurface, channel_view NotRun); real-browser CDP NOT_RUN (no Chromium). AC3: corrupt PNG + bogus --gradient rejected invalid_input exit 5 on CLI and MCP with equivalent codes, sentinel byte-identical no partial/staging writes; negative strength rejected at service before output creation; stale expected_revision at document service -> typed RevisionConflict zero mutation then current-revision applies (batch itself carries no revision input, declared); MCP --read-only permission_denied and CodeMode allowlist denial (exit 4 denied, zero writes); browser gains no filesystem capability. Focal on final tree (bld, CARGO_TARGET_DIR=target): illuminator_case_801 7 passed; editor-protocol 28 passed (12+4+11+1); editor-mcp-server real_catalog_matches_the_derivation 1 passed; sprite_illuminator_cli regression 5 passed. NOT_RUN: frontend node proofs (no npm ci in worktree), Bevy GPU lit witness (ignored, unchanged), JS provider lane inside committed tests (manual smoke above). Integration risk: pin 131->132 collides with TASK-798/799 same pin; at rebase union to 134 and regenerate golden/catalog/parity once.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD a36c7e7f7a57 tree 401c5a31619d; closed via scripts/backlog-close.mjs 2026-12-31. Integration on origin/main 54024fa: rebase + union measured passport 134 (atlas.pack/sprite.compose_export/illuminator.pack_set unique) and editor-cli pin 81; golden caps 134/134 passports, TS catalog + parity regenerated once. Focal re-run on united tree: illuminator_case_801 7/7, editor-protocol 28/28, real_catalog_matches_the_derivation 1/1, sprite_illuminator_cli 5/5, scene_cli 8/8, frontend node proofs PASS (catalog 134 == golden v4). Provider smoke re-run on united tree: mcp_calls=1 tools_used=illuminator.pack_set PACKED frames=2, byte-equal vs CLI in plan.json+color/emissive/normal atlas_0.png (normal sha256 cc2ec66f). Gates attempt2 RUST_TEST_THREADS=1 after attempt1 provider flake (5 orphans deleted 204x5): quick PASS, contracts PASS with REAL lane opensandbox-provider-tests 16/16 in checks[] (no notRun). Limits: WebMCP host-delivery NOT_RUN (no WebMcp surface; browser gains no filesystem capability); Bevy GPU lit witness ignored/unchanged.
<!-- SECTION:FINAL_SUMMARY:END -->
