---
id: TASK-238
title: Paridad semántica y Capability Passport
status: Done
assignee: []
created_date: '2026-12-24T08:52:45Z'
updated_date: '2026-12-25T09:19:05Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-236
  - TASK-237
priority: high
type: task
ordinal: 238000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Derivar catálogo existente de contratos reales; SDK/DSL/CLI/MCP/WebMCP/Code Mode para rigging y auditar restantes Studios; registrar huecos sin declarar PASS. Ancla: crates/editor-protocol/src/capabilities.rs Reutilizar core y Bevy; no crear motor, registro, SDK ni tracker paralelo. Una tarea por worker; respetar claims y alcance. Evidencia primaria: revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites. No reabrir Done. Paridad de interfaces aplicables y pruebas proporcionales; no certificar lo no ejecutado. Sucesora de TASK-233. Dependencias provisionales: R03, R04. [Propuesta R05 del paquete bevy2d-r3-integration.zip (baseline a608ed8, verificada = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Mismo escenario de rigging por adaptadores aplicables produce estado equivalente y errores equivalentes.
- [x] #2 Matriz generada con evidencia por capacidad, perfil e interfaz; huecos aplicables se reconcilian antes de aceptación.
- [x] #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente.
<!-- AC:END -->
