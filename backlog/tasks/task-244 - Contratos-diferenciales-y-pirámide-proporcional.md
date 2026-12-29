---
id: TASK-244
title: Contratos diferenciales y pirámide proporcional
status: Done
assignee: []
created_date: '2026-12-24T08:53:27Z'
updated_date: '2026-12-25T09:19:06Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-237
  - TASK-238
  - TASK-243
priority: high
type: task
ordinal: 244000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Reusar fixtures y oráculos; Rust puro para matemática, Bevy headless para runtime, offscreen para render, Playwright para UX; inventario sin huérfanos. Ancla: crates/editor-bevy/src/rig.rs Reutilizar core y Bevy; no crear motor, registro, SDK ni tracker paralelo. Una tarea por worker; respetar claims y alcance. Evidencia primaria: revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites. No reabrir Done. Paridad de interfaces aplicables y pruebas proporcionales; no certificar lo no ejecutado. Sucesora de TASK-200. Dependencias provisionales: R04, R05, R10. [Propuesta R11 del paquete bevy2d-r3-integration.zip (baseline a608ed8, verificada = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Pruebas detectan fallos deliberados y preservan cobertura previa; comparar resultados entre perfiles.
- [x] #2 Medir duración y coste de suites antes/después; selección por impacto con fallback completo si incertidumbre.
- [x] #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente.
<!-- AC:END -->
