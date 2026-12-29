---
id: TASK-259
title: Reconciliación incremental del runtime Bevy
status: Done
assignee: []
created_date: '2026-12-24T11:30:28Z'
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
ordinal: 259000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Aplicar cambios por instancia y tipo, conservar último runtime válido ante rechazo; medir coste de edición y continuidad de playback. Anclas: crates/editor-bevy/src/rig_runtime.rs. Reutilizar core, Bevy y servicios existentes; paridad aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; pruebas proporcionales Rust/headless primero; PipelineK local, sin GitHub Actions. Livingstone aplazado. Sucesoras/reconciliación: TASK-237 (Done, no reabrir). [Propuesta F02 del paquete bevy2d-creative-composition-r3-reconciled.zip (baseline a1712409; HEAD al integrar d206cee con PG01-PG11 ya incorporadas); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Editar un hueso conserva entidades no afectadas; candidato inválido conserva runtime anterior; equivalencia headless y preview y render real.
- [x] #2 Supervisor verifica evidencia primaria: commit, comando, artefacto, PASS/FAIL/NOT_RUN y límites; no cerrar con AC pendiente.
<!-- AC:END -->
