---
id: TASK-418
title: >-
  Ruta de apply multi-op con Gallery en el kernel del modelo: mismo aislamiento
  que Undo/Redo
status: Done
assignee: []
created_date: '2026-12-25T15:07:57Z'
updated_date: '2026-12-25T16:47:07Z'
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
- [x] #1 Fallo inyectado en apply multi-op con Gallery deja store/documento/historial coherentes o recuperacion explicita, probado con tests
- [x] #2 Contratos de apply y errores publicos preservados
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: pending_change_set 16/16 y changeset_service integracion 10/10 sobre ef92d44. Antes un fallo a mitad de apply multi-op dejaba el store Gallery divergente en silencio; ahora journal provisional en el kernel + materializacion con rollback (o RECOVERY REQUIRED) y rollback tambien si el guardado CAS pierde. Errores publicos y semantica de grupo preservados; lane WASM parcial explicita intacta por diseno.
<!-- SECTION:FINAL_SUMMARY:END -->
