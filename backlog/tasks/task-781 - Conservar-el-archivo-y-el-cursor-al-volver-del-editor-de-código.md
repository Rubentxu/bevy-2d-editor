---
id: TASK-781
title: Conservar el archivo y el cursor al volver del editor de código
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:02Z'
updated_date: '2026-12-31T05:30:52Z'
labels:
  - estudios-2d
  - código
  - agent-first
dependencies: []
references:
  - frontend/src/components/CodeEditor.tsx
  - frontend/src/components/AppShell.tsx
priority: medium
ordinal: 781000
workflow_history:
  - at: '2026-12-29T10:46:02Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Ampliar la superficie actual puede cubrir los diálogos de salida y perder el borrador.

Reutilizar TASK-492, TASK-510, TASK-551. Punto de entrada en frontend/src/components/CodeEditor.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Abrir archivo a ventana completa, editar y cambiar de herramienta. Cancelar mantiene cursor, selección y borrador. Guardar y volver recupera el archivo.
- [ ] #2 La lectura por el agente tras guardar coincide con el contenido y la revisión persistidos. Cambiar la vista no concede ejecución de código.
- [ ] #3 Simular conflicto externo y fallo de escritura. Mantener el borrador y devolver foco al editor. Probar Escape y navegación solo por teclado.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T10:34:12Z

---

Reserved by mcode-goal on branch mcode/task-781 (worktree /var/tmp/mcode-781) for TASK-781 implementation. Base origin/main 6d0fb71.

---

created: 2026-12-30T11:18:40Z

---

Implementation evidence (branch mcode/task-781 on origin/main 6d0fb71, no push): fca9536 claim, 3084c31 feat(code) keep file/draft/cursor, 1e52922 focal spec (port 53781), 16f8dd9 full-serial wiring. AC1: return session held above the unmounting editor (App codeSessionRef via controller) reopens the last file at its cursor on return; cancel on both guard dialogs refocuses the editor keeping draft+selection+dirty. AC2: strict save re-reads storage before writing; post-save read_source_file (agent path) verified byte-exact; hot_reload_source_wasm spy counts zero across open/mode view changes and fires only on save. AC3: decideSaveConflict refuses external overwrites (draft kept, storage untouched, dialog re-arms, Escape returns focus); simulated write failure keeps the draft and retry saves; file list Tab+Enter operable, CodeMirror tab-focus mode ends the Tab trap, dialog Tab trap + Escape proven keyboard-only. Verification: tsc 0; node proofs --profile quick PASS (code-file-intent 127 assertions incl. 12 new); Playwright task781 6/6 (was 1/6 RED), regressions task492 3/3 + task510 4/4 + code-editor 8/8; eslint-ratchet OK no new debt; inventory cohort-union pin and budget --check PASS (specs 305/305, configs 110). Limits: conflict guard is read-then-write (TOCTOU window remains between check and write); no PipelineK gates run in this lane per delegation; task left In Progress for integrator close.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 7d8e7c7a0512 tree a265f56292d6; closed via scripts/backlog-close.mjs 2026-12-31. Integration close on rebased tree over origin/main 163e429: quick+contracts PipelineK SUCCESS receipts valid for HEAD 7d8e7c7a0512 tree a265f56292d6; opensandbox-provider-tests NOT_RUN (0/16 executed, no TASK189_TEST_OPENSANDBOX_URL) declared, never PASS; focal evidence re-executed on the rebased tree: task781-code-editor-return 6/6, task492 3/3 in own lane (one combined-invocation flake observed, green isolated twice), task510 4/4, code-editor 8/8, node-proofs quick PASS incl code-file-intent 127 assertions, inventory.test PASS and budget --check PASS with measured counts specs 315/315 configs 122/106 full-union 224.
<!-- SECTION:FINAL_SUMMARY:END -->
