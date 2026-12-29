---
id: TASK-242
title: Motion Doctor y Asset Doctor accionables
status: Done
assignee: []
created_date: '2026-12-24T08:53:13Z'
updated_date: '2026-12-25T09:19:06Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-237
  - TASK-238
priority: medium
type: task
ordinal: 242000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Ampliar diagnóstico existente con referencias, severidad, método y evidencia; separar métricas de juicios artísticos; consultas selectivas. Ancla: crates/editor-application/src/doctor/motion.rs Reutilizar core y Bevy; no crear motor, registro, SDK ni tracker paralelo. Una tarea por worker; respetar claims y alcance. Evidencia primaria: revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites. No reabrir Done. Paridad de interfaces aplicables y pruebas proporcionales; no certificar lo no ejecutado. Sucesora de TASK-230. Dependencias provisionales: R04, R05. [Propuesta R09 del paquete bevy2d-r3-integration.zip (baseline a608ed8, verificada = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Detectar defectos controlados de rig, pesos, contacto y referencias; no confundir evaluación artística con garantía.
- [x] #2 Diagnóstico accesible desde SDK y GUI; corrección autorizada y verificación focal.
- [x] #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente.
<!-- AC:END -->
