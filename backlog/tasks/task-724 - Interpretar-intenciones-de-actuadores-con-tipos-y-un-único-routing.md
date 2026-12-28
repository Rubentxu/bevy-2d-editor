---
id: TASK-724
title: Interpretar intenciones de actuadores con tipos y un único routing
status: Done
assignee: []
created_date: '2026-12-28T21:45:41Z'
updated_date: '2026-12-28T22:34:10Z'
labels:
  - r26
  - r26-b23
  - runtime
dependencies:
  - TASK-702
  - TASK-711
priority: medium
ordinal: 724000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b23 · P1 · fuentes: R26-06
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Field strings, PortValue y reglas Action/Bool repetidas; emit_signal tiene semántica distinta que debe caracterizarse.

Propietario funcional: runtime. Alcance candidato: crates/editor-model/src/runtime/actuator_bus.rs, crates/editor-bevy/src/logic_evaluator.rs, crates/editor-bevy/src/actuator_bus.rs, crates/editor-bevy/src/preview_runtime.rs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-664, TASK-681.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-model/src/runtime/actuator_bus.rs#L13
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/logic_evaluator.rs#L879
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/actuator_bus.rs#L140
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/preview_runtime.rs#L3998

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Unitarios del dueño y diferenciales del runtime; verificar catálogo de nodos.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 ActuatorIntent/Trigger/SignalId tipados, extensiones conservadas y validadas; wire se mantiene mediante adaptador.
- [x] #2 Matriz Action/Bool(true)/false y emit_signal documenta semánticas antes de consolidar.
- [x] #3 Misma intención en Preview/Player/headless produce mismo efecto cuando se declara equivalente.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada con commit 74d8d04 (verificado por supervisor: 6 ficheros, ActuatorIntent presente). Tipos puros SignalId/Trigger/ActuatorIntent con adaptadores al wire intacto; routing único por consumidor con puertas unificadas y emit_signal conservando su semántica Action-only. Evidencia en worktree aislado: editor-model --lib 805 passed/1 ignored, actuator_bus 14, logic_evaluator 71, paridad/headless verdes, play-window bin 40 passed (bld). NOT_RUN honestos: workspace completo, gates PipelineK y la divergencia preexistente de impulse en edit-preview queda fuera de la equivalencia declarada. Rama temporal task-724-b23 residual por packed-refs.lock obsoleto (no bloqueante).
<!-- SECTION:FINAL_SUMMARY:END -->
