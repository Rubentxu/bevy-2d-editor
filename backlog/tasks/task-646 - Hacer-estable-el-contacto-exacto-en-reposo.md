---
id: TASK-646
title: Hacer estable el contacto exacto en reposo
status: Done
assignee: []
created_date: '2026-12-28T09:35:29Z'
updated_date: '2026-12-28T10:35:38Z'
labels:
  - fisica
  - r24
  - r24-02
dependencies: []
priority: high
ordinal: 646000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-02 · El punto usa desigualdad estricta y segment_crosses_box incluye el borde, incluso en reposo. match_state.rs:220 repite la discrepancia en peligros y metas.
Compartir política de borde por versión entre punto y barrido en collision y match_state. Preservar el comportamiento histórico de 10 Hz y comprobar el nivel 3 de TASK-643.
Antecedentes TASK-636
Base 1245cc5 · crates/gameplay-runtime/src/collision.rs:179
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A 60 Hz los dos primeros ticks inmóviles coinciden en el borde y a ±0,01 de cada semiextensión. Un cruce completo sigue detectándose.
- [x] #2 Un paso exterior y un respawn sin historial no producen contacto fantasma. Los replays históricos mantienen sus resultados.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
ContactEdgePolicy versionada (Strict actual) compartida por punto y barrido en collision.rs y match_state.rs; versión histórica 10 Hz verbatim para replays. Evidencia: suite gameplay-runtime verde reverificada por supervisor (62 tests) + validador 590 nivel-3 win 4/4 y 8/8 niveles del worker (--skip-package; paquete y window_interaction NOT_RUN declarados). Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
