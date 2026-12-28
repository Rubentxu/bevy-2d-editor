---
id: TASK-646
title: Hacer estable el contacto exacto en reposo
status: To Do
assignee: []
created_date: '2026-12-28T09:35:29Z'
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
- [ ] #1 A 60 Hz los dos primeros ticks inmóviles coinciden en el borde y a ±0,01 de cada semiextensión. Un cruce completo sigue detectándose.
- [ ] #2 Un paso exterior y un respawn sin historial no producen contacto fantasma. Los replays históricos mantienen sus resultados.
<!-- AC:END -->
