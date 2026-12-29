---
id: TASK-236
title: Servicio semántico de rigging compartido
status: Done
assignee: []
created_date: '2026-12-24T08:52:30Z'
updated_date: '2026-12-25T09:19:05Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-234
  - TASK-235
priority: high
type: task
ordinal: 236000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Extraer orquestación de mutaciones a aplicación; reutilizar operaciones puras y log de comandos; errores FK explícitos, revisiones y deltas. Ancla: crates/editor-bevy/src/wasm_rig_studio.rs Reutilizar core y Bevy; no crear motor, registro, SDK ni tracker paralelo. Una tarea por worker; respetar claims y alcance. Evidencia primaria: revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites. No reabrir Done. Paridad de interfaces aplicables y pruebas proporcionales; no certificar lo no ejecutado. Sucesora de TASK-218. Dependencias provisionales: R01, R02. [Propuesta R03 del paquete bevy2d-r3-integration.zip (baseline a608ed8, verificada = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Crear rig, editar hueso, IK, pesos, skin y clip mediante servicio nativo; conflicto no muta.
- [x] #2 WASM usa mismo servicio; undo/redo y errores estructurados comprobados.
- [x] #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente.
<!-- AC:END -->
