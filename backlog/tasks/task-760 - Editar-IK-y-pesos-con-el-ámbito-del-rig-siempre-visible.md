---
id: TASK-760
title: Editar IK y pesos con el ámbito del rig siempre visible
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:55Z'
updated_date: '2026-12-29T20:39:27Z'
labels:
  - estudios-2d
  - rig
  - agent-first
dependencies:
  - TASK-758
references:
  - frontend/src/components/RigStudioPanel.tsx
  - crates/editor-bevy/src/wasm_rig_studio.rs
priority: high
ordinal: 760000
workflow_history:
  - at: '2026-12-29T10:45:56Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Una pose local puede confundirse con la definición compartida al trabajar con dos instancias.

Reutilizar TASK-211, TASK-213, TASK-234, TASK-235. Punto de entrada en frontend/src/components/RigStudioPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cambiar entre dos instancias muestra su identificador, el efector, la piel activa y las influencias del vértice seleccionado. Distinguir los controles de definición y los locales.
- [ ] #2 Contrastar rig.set_ik_target, rig.set_vertex_weight y rig.set_active_skin con rig.get. Un peso inválido conserva el estado.
- [ ] #3 Aplicar rig.set_instance_bone_rotation en A deja B intacta. Guardar y abrir preserva la separación y el deshacer revierte solo la edición esperada.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T19:31:45Z

---

Reserva mcode-goal: worktree /var/tmp/mcode-760 rama mcode/task-760 desde 412c020; worker paralelo TASK-759 con ficheros disjuntos (RigStudioPanel.tsx, wasm_rig_studio.rs reservados aqui). No duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 269a3810f1fa tree e10c5b000f51; closed via scripts/backlog-close.mjs 2026-12-29. TASK-760 integrado en origin/main@269a3810f1fa (ff desde 412c020; fetch sin avance, rebase no-op). Focales esta ronda: bld rust cargo test -p editor-model rig_studio 14 passed; bld rust cargo test -p editor-application --test rig_parity task760 2 passed; EDITOR_SCENE_CLI=/var/mnt/DiscoChino2-fast/cargo-targets/debug/editor-scene-cli bld e2e npx playwright test --config playwright.task760.config.ts 2 passed. Gates: bld rust pipelinek run pipelines/ci/quick.pipeline.kts SUCCESS (quick.json head=269a3810f1fa tree=e10c5b000f51 runId=run-1798575160-1910296-5bd04561a736965e); bld rust pipelinek run pipelines/gates/contracts.pipeline.kts SUCCESS (contracts.json head=269a3810f1fa tree=e10c5b000f51 runId=run-1798576113-2223729-2a37131bebd17b6f; NOT_RUN opensandbox-provider-tests 0/16 sin TASK189_TEST_OPENSANDBOX_URL). Fix clippy clone_on_copy en commit separado 269a381. AC1 banner/efector/piel/influencias y definicion vs local: spec AC1+AC3 + rig_studio task760_selection_switch; AC2 parity GUI/CLI rig.set_ik_target/set_vertex_weight/set_active_skin vs rig.get con peso invalido conservando estado: spec AC2 + rig_parity task760_ac2 + task760_invalid_vertex_weight; AC3 rotacion instancia A aislada de B, save/reload y undo acotado: spec AC1+AC3 + rig_parity task760_ac3.
<!-- SECTION:FINAL_SUMMARY:END -->
