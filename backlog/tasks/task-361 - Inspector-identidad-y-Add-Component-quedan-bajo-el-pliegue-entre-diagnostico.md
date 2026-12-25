---
id: TASK-361
title: 'Inspector: identidad y Add Component quedan bajo el pliegue entre diagnostico'
status: Done
assignee: []
created_date: '2026-12-24T19:38:44Z'
updated_date: '2026-12-25T09:19:51Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 361000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido real a 950px de alto: con la entidad creada, COMPONENTS se corta al borde y Add Component queda fuera del viewport (y aprox 1011); al hacer rueda en el panel se llega a Runtime Preview, LOGIC STATE y PROJECTED INSTANCES antes que a la accion basica. Hay que reordenar el inspector recien seleccionada: identidad y componentes/Add Component visibles sin scroll, con el diagnostico despues o colapsado por defecto.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Al seleccionar una entidad, nombre/identidad y Add Component son visibles sin scroll a 950px de alto
- [x] #2 Las secciones de diagnostico no empujan las acciones basicas fuera del pliegue
<!-- AC:END -->
