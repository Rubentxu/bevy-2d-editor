---
id: TASK-234
title: Atomicidad de poses y errores tipados
status: Done
assignee: []
created_date: '2026-12-24T08:52:15Z'
updated_date: '2026-12-25T09:19:05Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 234000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Validar todos los destinos antes de escribir; preservar estado ante rechazo; no reimplementar FK. Ancla: crates/editor-bevy/src/rig.rs Reutilizar core y Bevy; no crear motor, registro, SDK ni tracker paralelo. Una tarea por worker; respetar claims y alcance. Evidencia primaria: revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites. No reabrir Done. Paridad de interfaces aplicables y pruebas proporcionales; no certificar lo no ejecutado. Sucesora de TASK-210. Dependencias provisionales: ninguna. [Propuesta R01 del paquete bevy2d-r3-integration.zip (baseline a608ed8, verificada = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Una pose rechazada conserva todos los Transform y no emite éxito.
- [x] #2 Prueba focal Bevy verifica pose válida y fallo sin mutación; corregir Rustdoc.
- [x] #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente.
<!-- AC:END -->
