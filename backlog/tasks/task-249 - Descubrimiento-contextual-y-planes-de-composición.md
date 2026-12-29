---
id: TASK-249
title: Descubrimiento contextual y planes de composición
status: Done
assignee: []
created_date: '2026-12-24T11:25:51Z'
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
priority: high
type: task
ordinal: 249000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Unificar descubrimiento de lenses de escena y diseño sin duplicar registros; plan como datos con referencias a capacidades verificadas, dependencias y huecos. Anclas: crates/editor-application/src/design_lens.rs; crates/editor-protocol/src/lenses.rs. Reutilizar Bevy, core, registro, SDK, ChangeWorkbench y contratos existentes. Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; excepciones de contexto justificadas. Código no confiable exclusivamente OpenSandbox efectivo; autorización, presupuestos y cancelación. Pruebas Rust/headless primero, offscreen y smoke GUI proporcional. PipelineK local, sin GitHub Actions. Livingstone aplazado. Unificar descubrimiento, no fusionar innecesariamente las proyecciones de escena y diseño. Sucesoras/reconciliación: TASK-238, TASK-232 (Done, no reabrir). [Propuesta PG03 del paquete bevy2d-creative-composition-r3-reconciled.zip (baseline a1712409; HEAD al integrar d206cee con PG01-PG11 ya incorporadas); reconciliada contra el backlog vigente sin reabrir Done.] Refinamiento R3-Reconciled: descripción actualizada según auditoría; dependencias con F0x incorporadas.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Consulta paginada devuelve referencias resolubles y capacidades disponibles; plan con capacidad ausente informa bloqueo sin inventar operaciones; SDK/MCP equivalentes.
- [x] #2 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC.
<!-- AC:END -->
