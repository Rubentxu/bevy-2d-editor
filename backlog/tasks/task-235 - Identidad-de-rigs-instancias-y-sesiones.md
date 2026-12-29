---
id: TASK-235
title: Identidad de rigs, instancias y sesiones
status: Done
assignee: []
created_date: '2026-12-24T08:52:23Z'
updated_date: '2026-12-25T09:19:05Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 235000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Separar definición reutilizable, instancia y selección del editor usando registro existente; migración compatible de extension_data. Ancla: crates/editor-model/src/rig_studio.rs Reutilizar core y Bevy; no crear motor, registro, SDK ni tracker paralelo. Una tarea por worker; respetar claims y alcance. Evidencia primaria: revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites. No reabrir Done. Paridad de interfaces aplicables y pruebas proporcionales; no certificar lo no ejecutado. Sucesora de TASK-207. Dependencias provisionales: ninguna. [Propuesta R02 del paquete bevy2d-r3-integration.zip (baseline a608ed8, verificada = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Dos instancias comparten definición y tienen poses independientes.
- [x] #2 Roundtrip de documento legado, undo y referencias estables sin pérdida.
- [x] #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente.
<!-- AC:END -->
