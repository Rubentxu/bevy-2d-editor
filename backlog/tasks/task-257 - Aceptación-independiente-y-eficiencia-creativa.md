---
id: TASK-257
title: Aceptación independiente y eficiencia creativa
status: Done
assignee: []
created_date: '2026-12-24T11:27:01Z'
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
  - TASK-251
  - TASK-253
  - TASK-256
  - TASK-262
  - TASK-261
priority: high
type: task
ordinal: 257000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Verificar R3 y nuevo flujo desde checkout limpio, sin modificar core durante aceptación; medir llamadas, tokens si disponibles, bytes, latencia, tiempo de validación y coste de generación; preservar regresiones. Anclas: crates/editor-protocol/src/capabilities.rs. Reutilizar Bevy, core, registro, SDK, ChangeWorkbench y contratos existentes. Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; excepciones de contexto justificadas. Código no confiable exclusivamente OpenSandbox efectivo; autorización, presupuestos y cancelación. Pruebas Rust/headless primero, offscreen y smoke GUI proporcional. PipelineK local, sin GitHub Actions. Livingstone aplazado. Sucesoras/reconciliación: TASK-246, TASK-243, TASK-244 (Done, no reabrir). [Propuesta PG11 del paquete bevy2d-agent-first-creative-composition.zip (baseline a171240908, = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Ejecutar dos composiciones reutilizando piezas, fallo deliberado, exportación ejecutable, OpenSandbox real y GUI; matriz PASS/FAIL/NOT_RUN por interfaz; benchmark frío/caliente con baseline y límites; no cerrar con huecos críticos.
- [x] #2 Reejecutar Composition Lab con SDK/OpenSandbox, GUI y exportación real; contrastar huecos R3 y regresiones, medir llamadas, bytes y tiempos; tokens solo si disponibles.
- [x] #3 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC.
<!-- AC:END -->
