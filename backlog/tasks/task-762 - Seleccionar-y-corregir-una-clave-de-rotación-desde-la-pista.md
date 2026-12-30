---
id: TASK-762
title: Seleccionar y corregir una clave de rotación desde la pista
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:56Z'
updated_date: '2026-12-30T13:11:43Z'
labels:
  - estudios-2d
  - animación
  - agent-first
dependencies:
  - TASK-761
references:
  - frontend/src/components/RigStudioPanel.tsx
  - crates/editor-bevy/src/wasm_rig_studio.rs
priority: high
ordinal: 762000
workflow_history:
  - at: '2026-12-29T10:45:56Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El deslizador de 10 ms puede redondear una clave. La edición debe apuntar a la clave elegida aunque el cursor indique un tiempo cercano.

Reutilizar TASK-214, TASK-218, TASK-234. Punto de entrada en frontend/src/components/RigStudioPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Seleccionar chest, clave 3, fija su identidad y valor. Tab y flechas permiten operarla. La pista de traslación no ofrece edición de rotación.
- [ ] #2 Aplicar 0,37 rad también por rig.edit_clip_rotation_key y comparar el clip persistido. Undo y Redo recuperan los valores sin modificar las vecinas.
- [ ] #3 Probar tiempos fraccionarios, cambio de clip concurrente e índice inválido. Una referencia caducada no escribe en el clip siguiente.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD fab1b1b50b77 tree de85f0b3287d; closed via scripts/backlog-close.mjs 2026-12-30. TASK-762 integrated: rebased onto origin/main 52c3b25, HEAD fab1b1b50b77f029f5da1692c0cbc19e06970ff4 tree de85f0b3287ddc14ccc3df17cb8f83dc34789f03c7d6afa4c37490fbca669f1a; focal re-executed on rebased tree: editor-model task762_* 3/3, editor-application task762_rig_key_edit 3/3, playwright task762 spec 1/1 (15.1s), inventory union measured 214, budget counts measured specs 305/305 rust 254 configs 112; gates: quick SUCCESS + contracts SUCCESS (bld rust pipelinek, receipts quick+contracts for fab1b1b/de85f0b3), opensandbox-provider-tests NOT_RUN 0/16 without TASK189_TEST_OPENSANDBOX_URL (never PASS)
<!-- SECTION:FINAL_SUMMARY:END -->
