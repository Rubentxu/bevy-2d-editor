---
id: TASK-241
title: Character Blueprint componible
status: Done
assignee: []
created_date: '2026-12-24T08:53:06Z'
updated_date: '2026-12-25T09:19:05Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-237
  - TASK-238
  - TASK-240
priority: high
type: task
ordinal: 241000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Componer geometría, rig, skins, clips y física existentes mediante referencias; sin modelo de personaje paralelo. Ancla: crates/editor-model/src/rig_templates.rs Reutilizar core y Bevy; no crear motor, registro, SDK ni tracker paralelo. Una tarea por worker; respetar claims y alcance. Evidencia primaria: revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites. No reabrir Done. Paridad de interfaces aplicables y pruebas proporcionales; no certificar lo no ejecutado. Sucesora de TASK-219. Dependencias provisionales: R04, R05, R07. [Propuesta R08 del paquete bevy2d-r3-integration.zip (baseline a608ed8, verificada = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Bípedo y criatura generados mediante SDK con semillas y editables en GUI.
- [x] #2 Compartir rig entre variantes; reproducir animación y comportamiento en Bevy real.
- [x] #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente.
<!-- AC:END -->
