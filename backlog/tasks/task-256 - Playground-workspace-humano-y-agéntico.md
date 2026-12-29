---
id: TASK-256
title: Playground workspace humano y agéntico
status: Done
assignee: []
created_date: '2026-12-24T11:26:52Z'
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
  - TASK-250
  - TASK-252
  - TASK-254
  - TASK-255
  - TASK-261
priority: high
type: task
ordinal: 256000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Componer paneles existentes de selección, ChangeWorkbench, preview, variantes y diagnóstico; asistente opcional vía proveedor existente; ninguna lógica funcional exclusiva de React. Anclas: crates/editor-model/src/pending_change_set.rs. Reutilizar Bevy, core, registro, SDK, ChangeWorkbench y contratos existentes. Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; excepciones de contexto justificadas. Código no confiable exclusivamente OpenSandbox efectivo; autorización, presupuestos y cancelación. Pruebas Rust/headless primero, offscreen y smoke GUI proporcional. PipelineK local, sin GitHub Actions. Livingstone aplazado. Sucesoras/reconciliación: TASK-245 (Done, no reabrir). [Propuesta PG10 del paquete bevy2d-agent-first-creative-composition.zip (baseline a171240908, = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Desde proyecto vacío componer escena técnica, comparar variantes, anotar, aprobar y probar; repetir flujo por SDK/Code Mode sin navegador; abrir y editar mismo proyecto.
- [x] #2 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC.
<!-- AC:END -->
