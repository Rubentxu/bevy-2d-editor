---
id: TASK-245
title: Composition Lab consumible
status: Done
assignee: []
created_date: '2026-12-24T08:53:35Z'
updated_date: '2026-12-25T09:19:06Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-241
  - TASK-242
  - TASK-244
priority: high
type: task
ordinal: 245000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Desde proyecto vacío mediante SDK/OpenSandbox construir explorador, criatura y mecanismo con piezas compartidas; sin modificar core durante aceptación; Livingstone aplazado. Ancla: crates/editor-application/src/extension/generator/rig_templates.rs Reutilizar core y Bevy; no crear motor, registro, SDK ni tracker paralelo. Una tarea por worker; respetar claims y alcance. Evidencia primaria: revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites. No reabrir Done. Paridad de interfaces aplicables y pruebas proporcionales; no certificar lo no ejecutado. Sucesora de TASK-205. Dependencias provisionales: R08, R09, R11. [Propuesta R12 del paquete bevy2d-r3-integration.zip (baseline a608ed8, verificada = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Escenario técnico jugable con entradas reales, objetivo y fallo; personajes visibles y editables en GUI.
- [x] #2 Exportar y ejecutar fuera del editor; demostrar composición y registrar fricciones y límites.
- [x] #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente.
<!-- AC:END -->
