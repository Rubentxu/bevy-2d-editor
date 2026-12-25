---
id: TASK-412
title: Authoring de clips mediante semántica compartida
status: Done
assignee: []
created_date: '2026-12-25T14:53:23Z'
updated_date: '2026-12-25T16:02:24Z'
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
- [x] #1 GUI y SDK/CLI/MCP producen resultado semántico equivalente para slice elegido.
- [x] #2 Validación, errores, dirty, revisión y undo preservados según contrato.
- [x] #3 No duplicar reglas en adaptador WASM.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: rename_cascade 3/3 y logic_animation_cli 3/3 sobre 93b3d01 (binario editor-scene-cli reconstruido antes). Slice rename unificado en SceneDocument::rename_animation_clip_cascade: antes el SDK dejaba bindings colgando al nombre viejo; ahora cascada a entidades/instancias con linked_* en CLI/SDK y undo exacto; GUI focal verde con wasm reconstruido. MCP en vivo NOT_RUN (mismo comando CLI probado). Residuales delete/assign divergentes -> sucesora.
<!-- SECTION:FINAL_SUMMARY:END -->
