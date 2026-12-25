---
id: TASK-151
title: Avisar antes de recargar con cambios sin guardar (F-01 recarga silenciosa)
status: Done
assignee: []
created_date: '2026-12-16T16:02:13Z'
updated_date: '2026-12-25T09:19:18Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 151000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: F-01 TASK-144/confirmado TASK-145 F-16: recargar la pagina descarta el trabajo sin aviso. Alcance: aviso (beforeunload o guard equivalente) cuando haya cambios sin guardar, sin romper flujos de tests que recargan legitimately (mecanismo de bypass documentado para specs). Criterio: editar sin guardar + recargar muestra aviso; guardar antes permite recargar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Recargar con cambios sin guardar pide confirmacion
- [ ] #2 Sin cambios (o tras guardar) la recarga procede; specs que recargan siguen verdes
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrado e9005c8 + cableado PipelineK: guarda beforeunload nativa en App.tsx solo con sucio (logState.dirty/assetDirty/codeDirty); bypass documentado sessionStorage bevy2d:allow-unload para specs. Spec task151-reload-warn verde SOLO (dialogo beforeunload dismiss conserva, accept recarga, tras guardar recarga libre). Capturas /tmp/ux-fix-151/01..04 verificadas. Residuales declarados: (1) sucio del modo World no cubierto -> TASK-160; (2) bateria completa no ejecutada en la tarea (regla SOLO) -> se cubre en gate final PipelineK. task78/task96 guardan antes de recargar, sin impacto esperado.
<!-- SECTION:NOTES:END -->
