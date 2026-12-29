---
id: TASK-248
title: Propuestas transaccionales y preview de ChangeSets
status: Done
assignee: []
created_date: '2026-12-24T11:25:43Z'
updated_date: '2026-12-25T09:19:27Z'
labels:
  - agent-first
  - creative-composition
  - delivery:core
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-247
  - TASK-260
priority: high
type: task
ordinal: 248000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evolucionar ChangeWorkbench y comandos existentes; validar operaciones tipadas, revisión base, autorización, diff y aplicación atómica; preview descartable. Anclas: crates/editor-model/src/pending_change_set.rs. Reutilizar Bevy, core, registro, SDK, ChangeWorkbench y contratos existentes. Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; excepciones de contexto justificadas. Código no confiable exclusivamente OpenSandbox efectivo; autorización, presupuestos y cancelación. Pruebas Rust/headless primero, offscreen y smoke GUI proporcional. PipelineK local, sin GitHub Actions. Livingstone aplazado. Sucesoras/reconciliación: TASK-236, TASK-240 (Done, no reabrir). [Propuesta PG02 del paquete bevy2d-agent-first-creative-composition.zip (baseline a171240908, = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Proponer, inspeccionar, rechazar y aplicar desde SDK y GUI; conflicto o fallo conserva estado; undo/redo y permisos comprobados.
- [x] #2 ChangeSet usa revisión base observada, actor autorizado y operaciones tipadas; rechazo no publica candidatos ni altera el original.
- [x] #3 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC.
<!-- AC:END -->
