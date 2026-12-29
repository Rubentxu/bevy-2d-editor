---
id: TASK-250
title: Experimentos aislados y variantes parametrizadas
status: Done
assignee: []
created_date: '2026-12-24T11:26:00Z'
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
  - TASK-248
  - TASK-249
  - TASK-261
priority: high
type: task
ordinal: 250000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Componer generadores existentes en ramas/candidatos temporales con seed, parámetros, presupuesto y cancelación; reutilizar artefactos estructurados y revisiones. Anclas: crates/editor-application/src/extension/generator/sandbox.rs. Reutilizar Bevy, core, registro, SDK, ChangeWorkbench y contratos existentes. Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; excepciones de contexto justificadas. Código no confiable exclusivamente OpenSandbox efectivo; autorización, presupuestos y cancelación. Pruebas Rust/headless primero, offscreen y smoke GUI proporcional. PipelineK local, sin GitHub Actions. Livingstone aplazado. Sucesoras/reconciliación: TASK-239, TASK-240 (Done, no reabrir). [Propuesta PG04 del paquete bevy2d-agent-first-creative-composition.zip (baseline a171240908, = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Tres variantes reproducibles cuando deterministas, sin modificar base; cancelar limpia recursos; ejecución no confiable solo OpenSandbox; publicar variante seleccionada por ChangeSet.
- [x] #2 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC.
<!-- AC:END -->
