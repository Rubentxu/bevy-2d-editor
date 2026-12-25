---
id: TASK-419
title: 'Delete y assign de clips: misma semántica compartida que rename'
status: Done
assignee: []
created_date: '2026-12-25T16:02:24Z'
updated_date: '2026-12-25T17:12:04Z'
labels:
  - deuda-tecnica
dependencies: []
priority: medium
ordinal: 419000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Residual declarado de TASK-412 (slice rename completado): delete diverge — la GUI desvincula entidades (clip/clip_auto_play, reporta linked_entities, descarta playback) mientras el SDK dejaba bindings colgando sin reporte (logic_animation.rs). Assign diverge — la GUI admite clips no definidos y escribe clip_auto_play; el SDK exige clip definido (not_found), no escribe autoplay y al limpiar deja clip_auto_play residual. Unificar ambas operaciones en semantica de documento compartida reutilizando el patron de rename_animation_clip_cascade, sin duplicar reglas en el adaptador WASM.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Delete: GUI y SDK/CLI/MCP producen el mismo resultado semantico (desvinculacion y reporte) con contratos diferenciales
- [x] #2 Assign: misma validez de clip, escritura de autoplay y limpieza residual en todas las interfaces, con contratos diferenciales
- [x] #3 Errores, dirty, revision y undo preservados segun contrato; prueba GUI focal en verde
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: animation_clip 29/29 y logic_animation_cli 4/4 sobre 8ad8d39. Delete unificado (desvincula entidades+instancias+overrides con reporte; antes SDK colgaba bindings) y assign unificado (clip definido exigido + clip_auto_play siempre escrito; limpiar retira ambas claves) en semantica de documento compartida con CAS en el servicio. MCP stdio y GUI focal verdes declarados; transporte TS->MCP e2e NOT_RUN declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
