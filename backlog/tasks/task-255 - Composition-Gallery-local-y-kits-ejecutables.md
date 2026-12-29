---
id: TASK-255
title: Composition Gallery local y kits ejecutables
status: Done
assignee: []
created_date: '2026-12-24T11:26:43Z'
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
  - TASK-249
  - TASK-251
priority: medium
type: task
ordinal: 255000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Galería derivada de kits y ejemplos existentes, manifiestos con parámetros, licencia, receta, preview y prueba; sin marketplace ni registro paralelo. Anclas: crates/editor-application/src/design_lens.rs. Reutilizar Bevy, core, registro, SDK, ChangeWorkbench y contratos existentes. Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; excepciones de contexto justificadas. Código no confiable exclusivamente OpenSandbox efectivo; autorización, presupuestos y cancelación. Pruebas Rust/headless primero, offscreen y smoke GUI proporcional. PipelineK local, sin GitHub Actions. Livingstone aplazado. Sucesoras/reconciliación: TASK-232, TASK-245 (Done, no reabrir). [Propuesta PG09 del paquete bevy2d-agent-first-creative-composition.zip (baseline a171240908, = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Descubrir, previsualizar, instanciar y remixar dos composiciones distintas desde GUI y SDK; conflicto de dependencias no altera proyecto.
- [x] #2 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC.
<!-- AC:END -->
