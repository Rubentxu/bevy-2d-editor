---
id: TASK-240
title: Derivados incrementales y overrides
status: Done
assignee: []
created_date: '2026-12-24T08:52:59Z'
updated_date: '2026-12-25T09:19:05Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-235
  - TASK-239
priority: medium
type: task
ordinal: 240000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Reutilizar registro y recetas; invalidación por entradas, versión y parámetros; preservar cambios manuales compatibles y detectar conflictos. Ancla: crates/editor-model/src/atlas.rs Reutilizar core y Bevy; no crear motor, registro, SDK ni tracker paralelo. Una tarea por worker; respetar claims y alcance. Evidencia primaria: revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites. No reabrir Done. Paridad de interfaces aplicables y pruebas proporcionales; no certificar lo no ejecutado. Sucesora de TASK-208. Dependencias provisionales: R02, R06. [Propuesta R07 del paquete bevy2d-r3-integration.zip (baseline a608ed8, verificada = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cambiar apariencia compatible no regenera rig ni clip; cambios geométricos invalidan dependientes correctos.
- [x] #2 Fallo conserva revisión publicada; prueba de override y reconstrucción reproducible.
- [x] #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente.
<!-- AC:END -->
