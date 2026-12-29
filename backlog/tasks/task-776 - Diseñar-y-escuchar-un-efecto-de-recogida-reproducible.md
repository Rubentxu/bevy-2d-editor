---
id: TASK-776
title: Diseñar y escuchar un efecto de recogida reproducible
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:00Z'
updated_date: '2026-12-29T18:25:18Z'
labels:
  - estudios-2d
  - audio
  - agent-first
dependencies:
  - TASK-758
references:
  - crates/editor-model/src/audio_synth.rs
  - crates/editor-application/src/extension/generator/audio_synth.rs
priority: medium
ordinal: 776000
workflow_history:
  - at: '2026-12-29T10:46:00Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Se dispone de síntesis procedural y muestras de campaña. Es preciso distinguir generación de audio, programación del evento y escucha.

Reutilizar TASK-226, TASK-569, TASK-640. Punto de entrada en crates/editor-model/src/audio_synth.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En Sonido a ventana completa escoger un preset y semilla, editar la envolvente y reproducir o detener una muestra. Vincular el resultado a una recogida de prueba.
- [ ] #2 El generador Rust y el agente producen el mismo PCM con la misma receta. Comparar canales, frecuencia, muestras y huella tras exportar WAV.
- [ ] #3 Probar una recogida, un reinicio y dispositivo ausente. Registrar tick y una sola emisión. Sin salida física no afirmar escucha.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T13:41:08Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 3; worktree aislado /var/tmp/mcode-776; no duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD f0449ff55803 tree 87e5799da65f; closed via scripts/backlog-close.mjs 2026-12-29. Integration: rebase over origin/main 83f7c76 (79f0489) + fix 79b041c clippy result_large_err allow + fix f0449ff globals AUDIO_STUDIO_SESSION declaration. Re-verified on rebased tree: editor-model audio_synth 16 passed, editor-application audio_synth 7 passed, scene_cli 8 passed, tsc --noEmit exit 0, budget --check PASS (specs 292/292, configs 96/80), orphans PASS, inventory.test.mjs 126/126 (full union pin 201), Playwright task776 3/3 on own port 53776 with editor-scene-cli rebuilt from this tree and dev WASM rebuilt; receipts: bld rust pipelinek run pipelines/ci/quick.pipeline.kts SUCCESS and bld rust pipelinek run pipelines/gates/contracts.pipeline.kts SUCCESS for this HEAD+tree (opensandbox-provider-tests NOT_RUN 0/16; physical listening NOT_RUN by design, listening_verified=false, PCM/WAV+tick+single-emission evidence in AC2/AC3 specs). Conflicts resolved additively: playwright.full serial union (task782+task776), inventory counts measured with inventory() on rebased tree (specs 291->292, configs 95->96, unreferenced 79->80).
<!-- SECTION:FINAL_SUMMARY:END -->
