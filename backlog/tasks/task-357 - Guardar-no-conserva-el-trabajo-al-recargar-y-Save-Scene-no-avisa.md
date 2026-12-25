---
id: TASK-357
title: Guardar no conserva el trabajo al recargar y Save Scene no avisa
status: Done
assignee: []
created_date: '2026-12-24T19:38:17Z'
updated_date: '2026-12-25T09:19:50Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 357000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido real de auditoria UX: tras File Save Scene el indicador seguia Dirty (4 ops pending) sin feedback; con Save As hubo toast Saved scene ProbeScene y Saved to scenes/ProbeScene.scene.json, pero al recargar la pagina volvio Default Scene vacio y Assets seguia en Scenes 0, sin fichero ProbeScene en el repo ni descarga. Esperado: guardar persiste y la escena reaparece en Assets Scenes para reabrirla, o la UI avisa antes de perder cambios. Hay que rastrear donde escribe el store web en dev/build, por que la escena guardada no se lista, y dar feedback honesto en Save Scene (exito o error visible), mas aviso de cambios sin guardar al recargar la pestana.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Crear entidad, Save Scene, recargar: la entidad ywal sigue presente o el guardado fallo con error visible antes de recargar
- [x] #2 La escena de Save As aparece en Assets Scenes y se puede reabrir en la misma sesion
- [x] #3 Recargar con cambios sin guardar avisa en vez de perderlos en silencio
<!-- AC:END -->
