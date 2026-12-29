---
id: TASK-258
title: Autoridad canónica de rigs y migración
status: Done
assignee: []
created_date: '2026-12-24T11:30:20Z'
updated_date: '2026-12-25T09:19:27Z'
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
ordinal: 258000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Eliminar progresivamente el espejo mutable; lectura compatible v1/v2, escritura canónica, selección derivada. Anclas: crates/editor-model/src/rig_studio.rs. Reutilizar core, Bevy y servicios existentes; paridad aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; pruebas proporcionales Rust/headless primero; PipelineK local, sin GitHub Actions. Livingstone aplazado. Sucesoras/reconciliación: TASK-235, TASK-236 (Done, no reabrir). [Propuesta F01 del paquete bevy2d-creative-composition-r3-reconciled.zip (baseline a1712409; HEAD al integrar d206cee con PG01-PG11 ya incorporadas); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Dos instancias comparten definición sin contaminar poses; migración preserva IDs y undo; roundtrip de documentos anteriores.
- [x] #2 Supervisor verifica evidencia primaria: commit, comando, artefacto, PASS/FAIL/NOT_RUN y límites; no cerrar con AC pendiente.
<!-- AC:END -->
