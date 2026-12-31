---
id: TASK-803
title: Ejecutar un caso de efectos de sonido mediante una operación Rust verificable
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:08Z'
updated_date: '2026-12-31T18:06:22Z'
labels:
  - estudios-2d
  - agentes
  - agent-first
dependencies: []
references:
  - crates/editor-model/src/audio_synth.rs
  - crates/editor-protocol/src/inventory.rs
  - crates/editor-protocol/tests/capability_passport.rs
priority: medium
ordinal: 803000
workflow_history:
  - at: '2026-12-29T10:46:08Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Falta una garantía común de extremo a extremo para generar una muestra corta con semilla y preset. Aprovechar las órdenes, generadores o lotes existentes antes de añadir identificadores.

Reutilizar TASK-226, TASK-238, TASK-625. Punto de entrada en crates/editor-model/src/audio_synth.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un consumidor Rust puede generar una muestra corta con semilla y preset sin conducir la GUI. Descubrimiento describe entrada, efecto, permisos y restricciones. Una solicitud de dominio por lote y una lectura bastan en la ruta normal.
- [ ] #2 Con el mismo caso comparar PCM y frecuencia de muestreo entre servicio Rust, CLI, servidor SDK, MCP y Code Mode. En WebMCP verificar la sesión compatible o la entrega al host cuando requiere archivos. Acreditar por separado cada canal aplicable.
- [ ] #3 Repetir con entrada inválida, revisión caducada cuando proceda y permisos insuficientes. Sin escrituras parciales ni nuevas capacidades de filesystem en navegador. Rechazos equivalentes y lectura posterior independiente.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-31T07:16:41Z

---

Claimed by mcode-goal in worktree /var/tmp/mcode-803 branch mcode/task-803 for TASK-803 sound-effects Rust operation

---

created: 2026-12-31T07:31:24Z

---

Implementation evidence (branch mcode/task-803, not pushed): inventoried audio.render (132) over existing audio-render dispatch (TASK-226 SoundRecipe::export/render_audio + TASK-776 audio-render subcommand), ExternalWrite/project.external-write, surfaces CLI/SDK/MCP/CodeMode, no WebMcp (host --out delivery); MCP generic op audio.render in catalog.rs; CapabilityAbsence/capability_absence re-exported from editor-protocol lib.rs. AC1: Rust consumer renders short explosion preset seed 803 (800ms, 22050Hz, 17640 samples) via one SoundRecipe::export + one posterior WAV read, no GUI; passport + real capabilities payload name contract/effect/permission/surfaces (audio_case_803 rust_service_cli_and_model_agree_on_the_case). AC2 per channel with posterior read (file bytes == oracle, import_wav_pcm16_mono PCM+rate == model oracle, wav_fingerprint channels/rate/count equal): Rust service PASS, CLI PASS, SDK server PASS, MCP generic op PASS, Code Mode data-plan PASS (relative out confined to project, cwd=project) + allowlist discovery boundary (provider_unavailable asserted in committed tests, never success); manual OpenSandbox provider smoke on this revision (127.0.0.1:18089, mcp.call audio.render, --allow-external-write) completed mcp_calls=1 denied=0 fingerprint c17ba00e315038f5 and provider WAV byte-identical to CLI (sha256 47faeb40d513f2bbc4a03f84adbdda451cb83b4f19841a19983208ee0ee4d6ec, scratch /var/tmp/mcode-803-tmpdir/provider803, not credited by committed test). Seed sensitivity pinned (seed 804 differs). WebMCP: host delivery declared (no surface/tool, NotOnSurface, channel_view NotRun); real-browser CDP NOT_RUN (no Chromium run). Listening NOT_RUN audible: studio preview without host device = typed DeviceAbsent limit, listening_verified=false asserted (synthesis is not playback, LISTENING_STATUS); no physical device probe claimed. AC3: unknown preset + envelope overflow rejected invalid_input exit 5 CLI and MCP with equal codes, sentinel byte-identical no partial writes; Rust service UnknownPreset/MissingSeed typed, no file; stale expected_revision at RecipeRegistry publication gate (audio-render itself is pure preset+seed, no revision input, declared) -> typed RevisionConflict executor calls=0 revision unchanged published=None, current revision publishes case WAV exactly once; MCP --read-only permission_denied and CodeMode allowlist denial exit 4 zero writes; browser gains no filesystem capability. Focal on final tree (bld rust, CARGO_TARGET_DIR=/var/tmp/mcode-803/target, TMPDIR=/var/tmp/mcode-803-tmpdir): audio_case_803 8 passed; editor-protocol 28 passed (12+4+11+1); editor-application audio_synth 7 passed, scene_cli 8 passed (editor-cli pin 78->79), mcp_stdio 16 passed, code_mode 14 passed + 11 ignored (provider lane); editor-model audio_synth 16 passed; editor-mcp-server real_catalog_matches_the_derivation 1 passed. NOT_RUN: frontend node proofs (no npm ci in worktree; catalog regenerated by script), JS provider lane inside committed tests (manual smoke above), real-browser WebMCP CDP, physical listening. Integration risk: pin 131->132 collides with TASK-798/799/800/801 same pin; editor-cli pin 78->79 may collide with TASK-800 scene_cli pin; lib.rs absence re-export duplicates TASK-801 identical change (dedupe). At rebase union all new entries and regenerate capabilities.json/frontend catalog/parity matrix once, then recount pins.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 7c3cda3d484e tree 99b7f44d6186; closed via scripts/backlog-close.mjs 2026-12-31. Integration rebased on origin/main 07eacd1; united pins measured with fresh editor-scene-cli binary: passport 136 / editor-cli 83 (audio.render plus atlas.pack, sprite.compose_export, illuminator.pack_set, physics.simplify_rebake in GENERIC_OPS; single capability_absence re-export); golden capabilities.json + TS catalog + parity matrix regenerated once on united 136 tree. Focal re-run on united tree: audio_case_803 8/8, editor-protocol 29/29, audio_synth model 16/16 and application 7/7, scene_cli 8/8, mcp_stdio 18/18, code_mode 16 passed + 11 ignored, real_catalog 1/1. Manual OpenSandbox provider smoke re-run on united tree PASS: mcp.call audio.render explosion seed 803, mcp_calls=1 denied=0, fingerprint c17ba00e315038f5, provider WAV sha256 47faeb40d513f2bbc4a03f84adbdda451cb83b4f19841a19983208ee0ee4d6ec byte-identical to CLI (scratch /var/tmp/mcode-803-tmpdir/provider803u). Gates quick+contracts PASS on this HEAD+tree (contracts opensandbox-provider-tests REAL lane 16/16 executed=16 notRun=0; /sandboxes empty, no sandbox containers). Limits NOT_RUN honest: physical listening without host device (DeviceAbsent typed limit, listening_verified=false), real-browser WebMCP CDP; WebMCP host-delivery (no WebMcp surface, WAV delivered to host --out).
<!-- SECTION:FINAL_SUMMARY:END -->
