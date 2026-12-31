---
id: TASK-777
title: Revisar traducciones y variables del HUD en contexto
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:00Z'
updated_date: '2026-12-31T03:45:42Z'
labels:
  - estudios-2d
  - localización
  - agent-first
dependencies:
  - TASK-758
references:
  - crates/editor-application/src/localization_service.rs
  - crates/editor-semantic-cohort/tests/localization_service.rs
priority: medium
ordinal: 777000
workflow_history:
  - at: '2026-12-29T10:46:00Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El servicio permite lotes y detectar variables. Revisar texto sin su contexto provoca roturas en pantalla.

Reutilizar TASK-227. Punto de entrada en crates/editor-application/src/localization_service.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Ventana dedicada con árbol de claves, idiomas en paralelo, búsqueda y vista pseudo localizada del HUD. Volver conserva clave y pantalla. Distinguir estimación de medida real.
- [ ] #2 Repetir import_batch, resolve, placeholder_report y export_batch mediante un adaptador Rust público. Comparar valores, fallback y variables en dos idiomas.
- [ ] #3 Una variable perdida señala la clave. Una revisión obsoleta no sobrescribe la traducción. Reimportar sin cambios conserva el contenido.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T09:53:11Z

---

Claim mcode-777: reserved by mcode-goal on branch mcode/task-777 (worktree /var/tmp/mcode-777) from origin/main 39610a6. Implementing AC1-3: dedicated HUD localization window + public Rust adapter roundtrip.

---

created: 2026-12-30T10:12:15Z

---

Implementation evidence (branch mcode/task-777, base origin/main 39610a6): claim 5c8c658; Rust adapter+WASM bridge 1cc2ef7; HUD window UI 83f2968; spec wiring+inventory 2d47cec. Focal verification: bld rust cargo test -p editor-semantic-cohort --test localization_service = 8 passed (3 TASK-227 + 5 TASK-777: two-language roundtrip import/resolve/report/export, lost variable names key, stale revision no-overwrite, idempotent reimport, window view tree/search/pseudo estimate); editor-model localization 13 passed; wasm32 lib check editor-bevy passed; bld e2e playwright.task777 = 2 passed (24.0s on committed tree); tsc/prettier/node-proofs quick/budget --check/inventory union pin PASS. NOT_RUN: full PipelineK/workspace battery, SDK/MCP/DSL/WebMCP dispatch, Bevy-shaped HUD measurement (canvas real measure labelled), browser stale-write lane (proven in Rust tests). No push/merge/close by implementer.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 56c6a00390f8 tree 97e8ad68e65f; closed via scripts/backlog-close.mjs 2026-12-31. Integration TASK-777 rebased onto origin/main 16ad913: 5 implementation commits + 5 fix commits (prettier studio unions, clippy to_value + redundant_closure, wasm module order, LOCALIZATION_HUD_SESSION global declaration); HEAD pre-close 56c6a00390f8 tree 97e8ad68e65f. Gates with bld: quick SUCCESS and contracts SUCCESS (19 checks) with receipts in target/pipeline-receipts/{quick,contracts}.json valid for HEAD+tree; opensandbox-provider-tests NOT_RUN 0/16 (no TASK189_TEST_OPENSANDBOX_URL) declared, never counted PASS. Focal re-run on rebased tree: editor-semantic-cohort localization_service 8 passed, editor-model localization 13 passed, wasm32 editor-bevy check PASS, playwright task777 2 passed, tsc+prettier+eslint-ratchet(262=baseline,0 new)+node-proofs quick+budget --check PASS; inventory union measured 222 (specs 313, configs 120). Rebase conflicts resolved additively: TASK-774 illumination surface and TASK-777 localization surface both preserved (App/AppShell/StudioWindow/menus/panel-composition/engine-bridge/playwright.full/inventory union); no WebMCP catalog regeneration needed (no catalog files in diff).
<!-- SECTION:FINAL_SUMMARY:END -->
