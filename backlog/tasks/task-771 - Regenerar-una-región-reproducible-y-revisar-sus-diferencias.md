---
id: TASK-771
title: Regenerar una región reproducible y revisar sus diferencias
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:59Z'
updated_date: '2026-12-30T14:09:41Z'
labels:
  - estudios-2d
  - mundo
  - agent-first
dependencies:
  - TASK-770
  - TASK-768
references:
  - crates/editor-model/src/world_studio.rs
  - crates/editor-model/tests/world_studio.rs
priority: medium
ordinal: 771000
workflow_history:
  - at: '2026-12-29T10:45:59Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El generador ya dispone de semilla, versión, parámetros y capas. Hace falta inspeccionar el resultado antes de adoptarlo.

Reutilizar TASK-215, TASK-225. Punto de entrada en crates/editor-model/src/world_studio.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En Mundo elegir una región, comparar IntGrid, tiles y colocaciones y descartar sin modificar el documento.
- [ ] #2 Mismo manifiesto en GUI y generador Rust produce la misma huella canónica. Guardar el manifiesto basta para repetir el resultado.
- [ ] #3 Falta de semilla da error tipado. Una nueva semilla no reemplaza cambios manuales sin revisión de diferencias.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
author: mcode-goal
created: 2026-12-30T04:36:16Z

---

Claim: mcode/task-771 worktree /var/tmp/mcode-771 from origin/main 968f989. Implementador delegado.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD e34f8db9f15b tree df89f3bd665d; closed via scripts/backlog-close.mjs 2026-12-30. Integrated over origin/main 4fa2f26 (rebase e3af7cc..641884d + fix(lint) 73df610 + fix(quality) e34f8db); inventory conflicts resolved by measurement (configProjects full union=215 domain=66, currentCounts specs 306/306 rust 255 configs 113/97); focal re-run on rebased tree: editor-model world_studio 32 passed, editor-bevy world_region_bridge 1 passed, playwright task771-world-region-regen 1 passed, orphans/budget PASS, TASK-478 union test PASS; gates via bld: quick SUCCESS + contracts SUCCESS (22 stages; clippy-ratchet native/wasm/no-bevy OK, eslint-ratchet OK, prettier OK), receipts quick+contracts head=e34f8db tree=df89f3b; opensandbox-provider-tests NOT_RUN 0/16 (TASK189_TEST_OPENSANDBOX_URL unset), declared, not counted PASS.
<!-- SECTION:FINAL_SUMMARY:END -->
