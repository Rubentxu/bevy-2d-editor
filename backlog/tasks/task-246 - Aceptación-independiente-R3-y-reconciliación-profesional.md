---
id: TASK-246
title: Aceptación independiente R3 y reconciliación profesional
status: Done
assignee: []
created_date: '2026-12-24T08:53:42Z'
updated_date: '2026-12-25T09:19:06Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-245
  - TASK-239
  - TASK-240
  - TASK-244
priority: high
type: task
ordinal: 246000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Reejecutar desde checkout limpio; contrastar TASK-200/205/206/207/208/210/215/218/219/230/233 y gate R2; no cerrar por inventario. Ancla: crates/editor-protocol/src/capabilities.rs Reutilizar core y Bevy; no crear motor, registro, SDK ni tracker paralelo. Una tarea por worker; respetar claims y alcance. Evidencia primaria: revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites. No reabrir Done. Paridad de interfaces aplicables y pruebas proporcionales; no certificar lo no ejecutado. Sucesora de TASK-206. Dependencias provisionales: R12, R06, R07, R11. [Propuesta R13 del paquete bevy2d-r3-integration.zip (baseline a608ed8, verificada = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Revisión independiente ejecuta Composition Lab y comprueba paridad aplicable, OpenSandbox, runtime, GUI y exportación.
- [x] #2 Registrar PASS/FAIL/NOT_RUN por criterio, benchmark real y huecos restantes de atlas, física, material, mundo, audio y localización; no declarar aceptación global con huecos críticos.
- [x] #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente.
<!-- AC:END -->
