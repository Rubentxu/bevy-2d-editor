---
id: TASK-645
title: Distinguir recibo vigente de victoria demostrada
status: Done
assignee: []
created_date: '2026-12-28T09:35:20Z'
updated_date: '2026-12-28T11:12:13Z'
labels:
  - evidencia
  - r24
  - r24-01
dependencies: []
priority: high
ordinal: 645000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-01 · runtime.receipt presupone passed y runtime_verify_receipt reconstruye Passed en la línea 1083 aunque valid solo acredita la vinculación.
Conservar valid como indicador de vigencia, conservar el resultado declarado y publicar por separado la validación derivada de aserciones observadas. Mantener lectura de recibos históricos.
Antecedentes TASK-197
Base 1245cc5 · crates/editor-bevy/src/runtime_service.rs:944
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Una victoria observada con aserción satisfecha y recibo vigente se acredita. Un fallo vigente conserva su detalle y valid=true.
- [x] #2 Un passed declarado sin aserciones o con cero ticks queda sin verificar. Cambiar la revisión invalida la vinculación.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
valid/stale quedan como vigencia de vinculación; declared_outcome publica lo declarado sin reconstruir Passed; derived_validation recalculado desde la sesión viva (accredited solo con win observado, ticks>0 y vinculación vigente). Lectura histórica conservada. Evidencia: runtime_inspect627 -> 6 passed + consumidor persistent_server reverificado por el worker. Sin consumidores TS/CLI/MCP afectados. Commit f6da03c.
<!-- SECTION:FINAL_SUMMARY:END -->
