---
id: TASK-253
title: Sketch-to-Scene y Sketch-to-Rig
status: Done
assignee: []
created_date: '2026-12-24T11:26:26Z'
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
  - TASK-252
priority: medium
type: task
ordinal: 253000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Interpretar trazos estructurados y opcionalmente imagen mediante proveedor; producir geometría, objetivos IK y escenas editables con incertidumbre explícita; no nuevo motor. Anclas: crates/editor-model/src/geometry.rs; crates/editor-model/src/rig_ik.rs. Reutilizar Bevy, core, registro, SDK, ChangeWorkbench y contratos existentes. Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; excepciones de contexto justificadas. Código no confiable exclusivamente OpenSandbox efectivo; autorización, presupuestos y cancelación. Pruebas Rust/headless primero, offscreen y smoke GUI proporcional. PipelineK local, sin GitHub Actions. Livingstone aplazado. Sucesoras/reconciliación: TASK-209, TASK-210, TASK-211, TASK-241 (Done, no reabrir). [Propuesta PG07 del paquete bevy2d-agent-first-creative-composition.zip (baseline a171240908, = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Boceto de plataformas y pose genera candidato editable; ambigüedad requiere revisión; IK y geometría validados; sin proveedor IA funciona entrada vectorial.
- [x] #2 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC.
<!-- AC:END -->
