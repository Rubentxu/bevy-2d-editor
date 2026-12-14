---
id: TASK-94
title: 'Renombrar un clip existente es imposible: sin capacidad en GUI ni en backend'
status: In Progress
assignee: []
created_date: '2026-12-14T11:26:04Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 94000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido UX ciclo 3 (A1/F3): no existe renombrado de clip de animacion en la GUI ni capacidad dedicada en backend/modelo. El campo New clip name solo crea (duplica y deja huerfano el viejo); en cambio los marcadores de la misma seccion si se renombran. El usuario que creo un clip con un nombre provisional no puede corregirlo sin recrearlo y perder/reconfigurar marcadores.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Desde la GUI se puede renombrar un clip existente y el nuevo nombre se ve en la lista tras guardar/recargar
- [ ] #2 Renombrar no pierde marcadores ni ajustes del clip y los bindings por nombre quedan actualizados o avisados honestamente
- [ ] #3 Si el nombre ya existe, la UI muestra un error visible y no crea duplicados silenciosos
<!-- AC:END -->
