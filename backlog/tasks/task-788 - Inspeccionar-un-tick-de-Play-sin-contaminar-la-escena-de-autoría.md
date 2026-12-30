---
id: TASK-788
title: Inspeccionar un tick de Play sin contaminar la escena de autoría
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:04Z'
updated_date: '2026-12-30T06:19:09Z'
labels:
  - estudios-2d
  - juego
  - agent-first
dependencies: []
references:
  - frontend/src/components/RuntimePreviewInspector.tsx
  - frontend/src/components/PlayPreviewBanner.tsx
  - crates/editor-bevy/tests/replay_preview_differential.rs
priority: high
ordinal: 788000
workflow_history:
  - at: '2026-12-29T10:46:04Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La vista de juego necesita su propio encuadre y separación explícita entre datos transitorios y persistentes.

Reutilizar TASK-576, TASK-600, TASK-611, TASK-743. Punto de entrada en frontend/src/components/RuntimePreviewInspector.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Entrar en Juego, pausar, avanzar un tick e inspeccionar actor, cámara, input y recursos. Detener restaura selección, zoom e historial de autoría.
- [ ] #2 La cinta reproducida por la sesión de runtime y la interfaz coincide por tick para salto breve y aterrizaje. El cambio de foco no repite input.
- [ ] #3 Cancelar la aplicación de cambios conserva el documento original. Una segunda ejecución arranca sin eventos ni estados de la anterior.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T01:07:12Z

---

Claim: mcode-goal reserved /var/tmp/mcode-788 branch mcode/task-788 for TASK-788 single-tick Play inspection.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD b5f3f24b9a85 tree 1ab0e42aa778; closed via scripts/backlog-close.mjs 2026-12-30. Rebased onto origin/main 968f989, ff-pushed as b5f3f24 (claim+feat+tests+lint-fix). Measured on rebased tree: budget --check PASS (specs 302/302, configs 107/91, rust 250, full union 211), inventory.test.mjs 126/126, replay_preview_differential 3/3, editor-bevy preview lib focal 98/98, Playwright task788 focal 1 passed (27.3s) with fresh dev WASM. Receipts minted this run for HEAD b5f3f24 tree 1ab0e42a: quick SUCCESS (editor-model-lib 832), contracts SUCCESS all stages (opensandbox-provider-tests NOT_RUN 0/16, no TASK189_TEST_OPENSANDBOX_URL). Clippy-ratchet NEW lints and 3 thread_local globals fixed in b5f3f24.
<!-- SECTION:FINAL_SUMMARY:END -->
