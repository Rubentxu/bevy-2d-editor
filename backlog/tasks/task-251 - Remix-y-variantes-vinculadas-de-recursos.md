---
id: TASK-251
title: Remix y variantes vinculadas de recursos
status: Done
assignee: []
created_date: '2026-12-24T11:26:09Z'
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
  - TASK-258
priority: high
type: task
ordinal: 251000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Reutilizar registro de assets, recetas y overrides; copia independiente frente a variante vinculada, procedencia/licencia y análisis de impacto. Anclas: crates/editor-application/src/extension/generator/character_blueprint.rs. Reutilizar Bevy, core, registro, SDK, ChangeWorkbench y contratos existentes. Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; excepciones de contexto justificadas. Código no confiable exclusivamente OpenSandbox efectivo; autorización, presupuestos y cancelación. Pruebas Rust/headless primero, offscreen y smoke GUI proporcional. PipelineK local, sin GitHub Actions. Livingstone aplazado. Sucesoras/reconciliación: TASK-235, TASK-240, TASK-241 (Done, no reabrir). [Propuesta PG05 del paquete bevy2d-agent-first-creative-composition.zip (baseline a171240908, = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Remix de personaje y escena conserva referencias y licencia; cambio de apariencia compatible no reconstruye rig; conflicto de override explícito; export/import roundtrip.
- [x] #2 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC.
<!-- AC:END -->
