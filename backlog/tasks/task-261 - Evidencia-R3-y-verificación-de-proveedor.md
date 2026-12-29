---
id: TASK-261
title: Evidencia R3 y verificación de proveedor
status: Done
assignee: []
created_date: '2026-12-24T11:30:45Z'
updated_date: '2026-12-25T09:19:28Z'
labels:
  - agent-first
  - creative-composition
  - delivery:core
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 261000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recuperar evidencias primarias de R3, ejecutar solo huecos pertinentes; validar OpenSandbox real, límites, redacción de secretos y ausencia de fallback; no reabrir Done. Anclas: crates/editor-application/src/extension/generator/sandbox.rs; crates/editor-bevy/src/rig.rs. Reutilizar core, Bevy y servicios existentes; paridad aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; pruebas proporcionales Rust/headless primero; PipelineK local, sin GitHub Actions. Livingstone aplazado. Sucesoras/reconciliación: TASK-234, TASK-239, TASK-245, TASK-246 (Done, no reabrir). [Propuesta F04 del paquete bevy2d-creative-composition-r3-reconciled.zip (baseline a1712409; HEAD al integrar d206cee con PG01-PG11 ya incorporadas); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Veredicto por los 39 AC originales con evidencia vigente o NOT_RUN; proveedor real y Composition Lab ejecutados o bloqueo explícito; no declarar aceptación si falta criterio crítico.
- [x] #2 Supervisor verifica evidencia primaria: commit, comando, artefacto, PASS/FAIL/NOT_RUN y límites; no cerrar con AC pendiente.
<!-- AC:END -->
