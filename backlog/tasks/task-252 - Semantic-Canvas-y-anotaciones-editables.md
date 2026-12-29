---
id: TASK-252
title: Semantic Canvas y anotaciones editables
status: Done
assignee: []
created_date: '2026-12-24T11:26:17Z'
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
  - TASK-259
priority: high
type: task
ordinal: 252000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Adaptar viewport existente: selección por hit testing, trazos, región, trayectoria y objetivos IK; convertir a referencias y propuestas semánticas, no coordenadas de pantalla persistidas. Anclas: crates/editor-model/src/pending_change_set.rs. Reutilizar Bevy, core, registro, SDK, ChangeWorkbench y contratos existentes. Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; excepciones de contexto justificadas. Código no confiable exclusivamente OpenSandbox efectivo; autorización, presupuestos y cancelación. Pruebas Rust/headless primero, offscreen y smoke GUI proporcional. PipelineK local, sin GitHub Actions. Livingstone aplazado. Sucesoras/reconciliación: TASK-237, TASK-238 (Done, no reabrir). [Propuesta PG06 del paquete bevy2d-agent-first-creative-composition.zip (baseline a171240908, = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Humano señala plataforma y propone trayectoria, agente recibe referencia y revisión; cambio visible en Bevy tras aprobación; misma operación headless; smoke GUI real.
- [x] #2 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC.
<!-- AC:END -->
