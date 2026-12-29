---
id: TASK-237
title: Rigging Studio conectado a runtime Bevy
status: Done
assignee: []
created_date: '2026-12-24T08:52:38Z'
updated_date: '2026-12-25T09:19:05Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-234
  - TASK-235
  - TASK-236
priority: high
type: task
ordinal: 237000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Conectar carga, instancia, pose, slots, skinning y clips al preview y runtime real; SVG solo overlay; reutilizar jerarquía Bevy. Ancla: crates/editor-bevy/src/rig.rs Reutilizar core y Bevy; no crear motor, registro, SDK ni tracker paralelo. Una tarea por worker; respetar claims y alcance. Evidencia primaria: revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites. No reabrir Done. Paridad de interfaces aplicables y pruebas proporcionales; no certificar lo no ejecutado. Sucesora de TASK-218. Dependencias provisionales: R01, R02, R03. [Propuesta R04 del paquete bevy2d-r3-integration.zip (baseline a608ed8, verificada = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Personaje visible animado en preview y offscreen; dos instancias independientes.
- [x] #2 Headless y preview coinciden en poses y eventos dentro de tolerancia declarada; guardar/reabrir y despawn sin residuos.
- [x] #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente.
<!-- AC:END -->
