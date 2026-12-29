---
id: TASK-260
title: Revisiones de intención y respuestas incrementales
status: Done
assignee: []
created_date: '2026-12-24T11:30:37Z'
updated_date: '2026-12-25T09:19:28Z'
labels:
  - agent-first
  - creative-composition
  - delivery:core
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-258
priority: high
type: task
ordinal: 260000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Propagar revisión observada por consumidor hasta commit; distinguir preflight y CAS real; delta por defecto, snapshot explícito. Anclas: crates/editor-application/src/rig_service.rs; crates/editor-bevy/src/wasm_rig_studio.rs. Reutilizar core, Bevy y servicios existentes; paridad aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; pruebas proporcionales Rust/headless primero; PipelineK local, sin GitHub Actions. Livingstone aplazado. Sucesoras/reconciliación: TASK-236, TASK-238 (Done, no reabrir). [Propuesta F03 del paquete bevy2d-creative-composition-r3-reconciled.zip (baseline a1712409; HEAD al integrar d206cee con PG01-PG11 ya incorporadas); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Dos consumidores con misma revisión: segundo cambio incompatible rechazado sin pérdida; medir bytes y latencia; errores tipados.
- [x] #2 Supervisor verifica evidencia primaria: commit, comando, artefacto, PASS/FAIL/NOT_RUN y límites; no cerrar con AC pendiente.
<!-- AC:END -->
