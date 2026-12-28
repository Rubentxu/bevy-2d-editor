---
id: TASK-654
title: Inspeccionar una sesión sin recorrer toda la cinta
status: Done
assignee: []
created_date: '2026-12-28T09:36:45Z'
updated_date: '2026-12-28T12:02:27Z'
labels:
  - r24
  - r24-05
  - sesion
dependencies:
  - TASK-651
priority: medium
ordinal: 654000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-05 · snapshot_json recalcula inputs_hash para step e inspect. observability.rs:385 recorre toda la secuencia e incluye la longitud al inicio.
Ofrecer un resumen optativo para step e inspect que omita el cálculo completo. Mantener la respuesta anterior por defecto, usar el resumen en el consumidor frecuente y conservar runtime.tape para lotes.
Antecedentes TASK-627
Base 1245cc5 · crates/editor-bevy/src/runtime_service.rs:367
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 En 3600 avances unitarios resumidos el contador de entradas visitadas para la huella es cero. El recibo final coincide con la ruta completa para la misma cinta. Comparar coste antes y después con el caso de R24-17b.
- [x] #2 Tras cambiar el último input, la evidencia completa cambia. El resumen nunca devuelve una huella antigua ni la presenta como verificada.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
summary:true optativo en step/run/inspect: inputs_hash null, verified false, 0 entradas visitadas; defecto intacto y tape completo por lote; el modo forma parte de la intención idempotente (648). Evidencia: runtime_inspect627 -> 18 passed y fase TASK654_SUMMARY_COST del supervisor (n=3600 entries=0, mismo final_hash f3603950..., inspect_p50 233us vs 260us baseline 651). NOT_RUN: anunciar summary en el esquema del catálogo MCP (fuera de la propiedad; el parámetro ya se reenvía). Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
