---
id: TASK-418
title: >-
  Ruta de apply multi-op con Gallery en el kernel del modelo: mismo aislamiento
  que Undo/Redo
status: In Progress
assignee: []
created_date: '2026-12-25T15:07:57Z'
updated_date: '2026-12-25T16:40:10Z'
labels:
  - deuda-tecnica
dependencies: []
priority: medium
ordinal: 418000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Residual declarado de TASK-408: el aislamiento provisional/materializacion se hizo en undo/redo del servicio; la ruta de apply multi-op con operaciones Gallery en el kernel del modelo quedo fuera de alcance. Caracterizar si una op Gallery fallida dentro de un apply multi-op puede dejar efectos externos parciales y aplicar el mismo patron (journal provisional + materializacion con rollback) reutilizando ProvisionalGalleryJournal si encaja, sin cambiar semantica de grupo ni errores publicos.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Fallo inyectado en apply multi-op con Gallery deja store/documento/historial coherentes o recuperacion explicita, probado con tests
- [ ] #2 Contratos de apply y errores publicos preservados
<!-- AC:END -->
