---
id: TASK-804
title: >-
  Ejecutar un caso de regiones procedurales mediante una operación Rust
  verificable
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:08Z'
updated_date: '2026-12-31T21:43:16Z'
labels:
  - estudios-2d
  - agentes
  - agent-first
dependencies: []
references:
  - crates/editor-model/src/world_studio.rs
  - crates/editor-protocol/src/inventory.rs
  - crates/editor-protocol/tests/capability_passport.rs
priority: medium
ordinal: 804000
workflow_history:
  - at: '2026-12-29T10:46:08Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Falta una garantía común de extremo a extremo para generar una región con semilla y parámetros declarados. Aprovechar las órdenes, generadores o lotes existentes antes de añadir identificadores.

Reutilizar TASK-225, TASK-238, TASK-625. Punto de entrada en crates/editor-model/src/world_studio.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un consumidor Rust puede generar una región con semilla y parámetros declarados sin conducir la GUI. Descubrimiento describe entrada, efecto, permisos y restricciones. Una solicitud de dominio por lote y una lectura bastan en la ruta normal.
- [ ] #2 Con el mismo caso comparar hash de mundo y celdas derivadas entre servicio Rust, CLI, servidor SDK, MCP y Code Mode. En WebMCP verificar la sesión compatible o la entrega al host cuando requiere archivos. Acreditar por separado cada canal aplicable.
- [ ] #3 Repetir con entrada inválida, revisión caducada cuando proceda y permisos insuficientes. Sin escrituras parciales ni nuevas capacidades de filesystem en navegador. Rechazos equivalentes y lectura posterior independiente.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-31T07:32:07Z

---

Claim mcode-goal: implementing TASK-804 in mcode/task-804 worktree /var/tmp/mcode-804 (no push). Procedural regions verifiable Rust operation per AC1-3.

---

created: 2026-12-31T08:26:26Z

---

Implementation evidence (branch mcode/task-804, not pushed): inventoried world.generate (132) over existing seeded generation (TASK-225 world_studio::generate + canonical artifact of the world.generate recipe; TASK-771 region regeneration consumed for the stale-review lane), ExternalWrite/project.external-write, surfaces CLI/SDK/MCP/CodeMode, no WebMcp (host --out delivery); new world-generate scene_cli verb + MCP generic op world.generate; CapabilityAbsence/capability_absence re-exported from editor-protocol lib.rs. AC1: Rust consumer generates seed 804 40x24 (sea 0.6, cave 0.4x3, props 12@2.5, region 4,3 12x8) via one generate + one posterior artifact read, no GUI; passport + capabilities payload name contract/effect/permission/surfaces (world_case_804 rust_service_cli_and_model_agree_on_the_case). AC2 per channel with posterior read (artifact manifest hash + layer counts + region IntGrid/Wang cells rebuilt from canonical JSON == oracle; CLI artifact bytes == service bytes): Rust service PASS, CLI PASS, SDK server PASS, MCP generic op PASS, Code Mode data-plan PASS (relative out confined to project, cwd=project) + allowlist discovery boundary (provider_unavailable asserted in committed tests, never success). Case world_hash 5261acaa32e0efc08ee1136c9707c60f989ef205687435faeb8b9e418c70a34c, 450 cells/tiles, 12 objects; seed+1 differs. WebMCP: host delivery declared (no surface/tool, NotOnSurface, channel_view NotRun); real-browser CDP NOT_RUN (no Chromium run). JS provider lane NOT_RUN in this environment: three manual smokes vs local OpenSandbox 127.0.0.1:18089 (mcp.call world.generate, --allow-external-write, project-relative out) all stopped at sandbox creation setup_error 'read status: Resource temporarily unavailable (os error 11)' mcp_calls=0 while /health healthy and sandbox list empty; host docker ps unresponsive >40s (terminated). AC3: width 2, sea 1.5, out-of-grid region and partial region flags rejected invalid_input exit 5 CLI and MCP with equal codes, sentinel byte-identical no partial/temp writes; Rust service MissingSeed/InvalidParam typed, no file; stale review_hash + unreviewed seed change at adoption service -> UnreviewedChanges, state equal + posterior regenerate hash unchanged, fresh reviewed adoption succeeds (world-generate itself pure seed+params, no revision input, declared); MCP --read-only permission_denied and CodeMode allowlist denial exit 4 zero writes; browser gains no filesystem capability. Focal on final tree (bld rust, CARGO_TARGET_DIR=/var/tmp/mcode-804/target, TMPDIR=/var/tmp/mcode-804-tmpdir): world_case_804 7 passed; editor-protocol 28 passed (12+4+11+1); editor-model world_studio 32 passed; editor-application scene_cli 8 passed (editor-cli pin 78->79), mcp_stdio 16 passed, code_mode 14 passed + 11 ignored (provider lane); editor-mcp-server real_catalog_matches_the_derivation 1 passed. Clippy --all-targets on application+protocol: only pre-existing error in untouched editor-model/src/world.rs:83 (loop never loops); no diagnostics on 804 files. NOT_RUN: frontend node proofs (no npm ci in worktree; catalogs regenerated by script), JS provider lane (above), real-browser WebMCP CDP. Integration risk: pin 131->132 collides with TASK-798/799/800/801/803 same pin; editor-cli pin 78->79 may collide with TASK-800/803 scene_cli pin; lib.rs absence re-export duplicates TASK-799/801/803 identical change (dedupe). At rebase union all new entries and regenerate capabilities.json/frontend catalog/parity matrix once, then recount pins. Commits: 5ac2930 feat, bdfd24c test.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD fa0e7bc2a399 tree 8c297bf5b884; closed via scripts/backlog-close.mjs 2026-12-31. Integrated on origin/main: gates quick+contracts PASS receipts HEAD fa0e7bc tree 8c297bf; lane OpenSandbox REAL 16/16 executed PASS; pin union measured fresh binaries passport 138 editor-cli 85 (golden/TS/matrix regenerated once, GENERIC_OPS 7 season ops); provider smoke --program mcp.call world.generate PASS in calm (world_hash 5261acaa, 450 cells, 12 objects) superseding implementer EAGAIN NOT_RUN; limits: WebMCP host-delivery NOT_RUN (no WebMcp surface, no browser FS), real-browser CDP NOT_RUN
<!-- SECTION:FINAL_SUMMARY:END -->
