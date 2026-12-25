---
id: TASK-408
title: Aislar efectos externos de Undo y Redo de Gallery
status: Done
assignee: []
created_date: '2026-12-25T14:52:48Z'
updated_date: '2026-12-25T15:07:57Z'
labels:
  - deuda-tecnica
  - consolidacion-r5
  - area:history
  - clase:task
  - oleada:deuda-r5
dependencies: []
priority: high
type: task
ordinal: 408000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
DT-02: caracterizar fallos y separar evaluación provisional de materialización usando kernel existente.
Reserva: HISTORY
Referencias: crates/editor-application/src/changeset_service.rs
Antecedentes: TASK-263, TASK-264, TASK-375
Verificación: Tests con store en memoria y fallos inyectados; integración Gallery
Sucesora residual de TASK-263, TASK-264, TASK-375 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Evaluación provisional no modifica almacenamiento real.
- [x] #2 Fallo en cada fase mantiene documento, historial y recursos coherentes o recuperación explícita.
- [x] #3 Undo/Redo Gallery y conflictos preservan contratos.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: changeset_service focos 7 + integracion 9+7 en verde sobre 8644c02. Antes el trial de undo/redo escribia el store real (fallo en P1 dejaba el fichero creado/borrado con doc intacto); ahora ProvisionalGalleryJournal separa evaluacion de materializacion, con rollback de prefijo y RECOVERY REQUIRED tipado si el rollback falla. Residual declarado: ruta de apply multi-op con Gallery en el kernel del modelo -> sucesora.
<!-- SECTION:FINAL_SUMMARY:END -->
