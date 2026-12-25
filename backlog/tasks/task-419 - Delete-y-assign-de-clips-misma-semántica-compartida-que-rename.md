---
id: TASK-419
title: 'Delete y assign de clips: misma semántica compartida que rename'
status: In Progress
assignee: []
created_date: '2026-12-25T16:02:24Z'
updated_date: '2026-12-25T16:47:08Z'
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
- [ ] #1 Delete: GUI y SDK/CLI/MCP producen el mismo resultado semantico (desvinculacion y reporte) con contratos diferenciales
- [ ] #2 Assign: misma validez de clip, escritura de autoplay y limpieza residual en todas las interfaces, con contratos diferenciales
- [ ] #3 Errores, dirty, revision y undo preservados segun contrato; prueba GUI focal en verde
<!-- AC:END -->
