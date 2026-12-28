---
id: TASK-724
title: Interpretar intenciones de actuadores con tipos y un único routing
status: To Do
assignee: []
created_date: '2026-12-28T21:45:41Z'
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
- [ ] #1 ActuatorIntent/Trigger/SignalId tipados, extensiones conservadas y validadas; wire se mantiene mediante adaptador.
- [ ] #2 Matriz Action/Bool(true)/false y emit_signal documenta semánticas antes de consolidar.
- [ ] #3 Misma intención en Preview/Player/headless produce mismo efecto cuando se declara equivalente.
<!-- AC:END -->
