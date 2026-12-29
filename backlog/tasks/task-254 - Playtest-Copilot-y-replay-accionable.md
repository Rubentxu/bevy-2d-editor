---
id: TASK-254
title: Playtest Copilot y replay accionable
status: Done
assignee: []
created_date: '2026-12-24T11:26:34Z'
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
  - TASK-259
priority: high
type: task
ordinal: 254000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Exponer replay y diagnósticos existentes por SDK/CLI/MCP; inspección de primera divergencia, ventana de render y propuesta de corrección autorizada; no segundo simulador. Anclas: crates/gameplay-runtime/src/replay.rs. Reutilizar Bevy, core, registro, SDK, ChangeWorkbench y contratos existentes. Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; excepciones de contexto justificadas. Código no confiable exclusivamente OpenSandbox efectivo; autorización, presupuestos y cancelación. Pruebas Rust/headless primero, offscreen y smoke GUI proporcional. PipelineK local, sin GitHub Actions. Livingstone aplazado. Reutilizar replay existente; versionar digest y declarar límites de determinismo entre plataformas; no prometer reachability no soportada. Sucesoras/reconciliación: TASK-231, TASK-242, TASK-244 (Done, no reabrir). [Propuesta PG08 del paquete bevy2d-creative-composition-r3-reconciled.zip (baseline a1712409; HEAD al integrar d206cee con PG01-PG11 ya incorporadas); reconciliada contra el backlog vigente sin reabrir Done.] Refinamiento R3-Reconciled: descripción actualizada según auditoría; dependencias con F0x incorporadas.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Entradas reales reproducen escenario sobre Bevy; fallo deliberado detectado y localizado; corrección propuesta no aplicada sin permiso; replay GUI y headless contrastados.
- [x] #2 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC.
<!-- AC:END -->
