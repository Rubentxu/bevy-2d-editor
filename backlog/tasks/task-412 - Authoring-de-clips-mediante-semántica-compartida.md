---
id: TASK-412
title: Authoring de clips mediante semántica compartida
status: In Progress
assignee: []
created_date: '2026-12-25T14:53:23Z'
updated_date: '2026-12-25T15:46:57Z'
labels:
  - deuda-tecnica
  - consolidacion-r5
  - area:preview
  - clase:task
  - oleada:deuda-r5
dependencies: []
priority: high
type: task
ordinal: 412000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Caracterizar upsert/delete/rename de clips y conectar un slice a servicio existente.
Reserva: PREVIEW
Referencias: crates/editor-bevy/src/preview_runtime.rs, crates/editor-application/src/logic_animation.rs
Antecedentes: TASK-193, TASK-195, TASK-196
Verificación: Contratos diferenciales y prueba GUI focal
Sucesora residual de TASK-193, TASK-195, TASK-196 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 GUI y SDK/CLI/MCP producen resultado semántico equivalente para slice elegido.
- [ ] #2 Validación, errores, dirty, revisión y undo preservados según contrato.
- [ ] #3 No duplicar reglas en adaptador WASM.
<!-- AC:END -->
