---
id: TASK-262
title: Contratos de diagnóstico y presupuesto de pruebas
status: Done
assignee: []
created_date: '2026-12-24T11:30:54Z'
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
priority: medium
type: task
ordinal: 262000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Conservar herramientas existentes; medir gates frío/caliente, eliminar duplicación demostrada; corregir documentación obsoleta en módulos tocados. Anclas: pipelines/gates/contracts.pipeline.kts; tools/wasm-build/wasm-build.mjs; tools/pipeline-inventory/inventory.mjs. Reutilizar core, Bevy y servicios existentes; paridad aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; pruebas proporcionales Rust/headless primero; PipelineK local, sin GitHub Actions. Livingstone aplazado. Sucesoras/reconciliación: TASK-243, TASK-244, TASK-242 (Done, no reabrir). [Propuesta F05 del paquete bevy2d-creative-composition-r3-reconciled.zip (baseline a1712409; HEAD al integrar d206cee con PG01-PG11 ya incorporadas); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Inventario sin huérfanos, fallos deliberados detectados, baseline y comparación reproducibles; no reducir cobertura.
- [x] #2 Supervisor verifica evidencia primaria: commit, comando, artefacto, PASS/FAIL/NOT_RUN y límites; no cerrar con AC pendiente.
<!-- AC:END -->
