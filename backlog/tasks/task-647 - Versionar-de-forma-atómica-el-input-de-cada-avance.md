---
id: TASK-647
title: Versionar de forma atómica el input de cada avance
status: Done
assignee: []
created_date: '2026-12-28T09:35:39Z'
updated_date: '2026-12-28T10:39:01Z'
labels:
  - r24
  - r24-03
  - sesion
dependencies: []
priority: high
ordinal: 647000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-03 · step y run escriben held antes de avanzar. Con cero ticks o cancelación inicial cambia la entrada sin incrementar la revisión.
Centralizar la confirmación de avance en RuntimeSession. Contabilizar una revisión por acción con cambio de entrada o ticks ejecutados y conservar la semántica de runtime.input.
Antecedentes TASK-627
Base 1245cc5 · crates/editor-bevy/src/runtime_service.rs:564
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 step y run con cero ticks y cambio de dirección dejan tick intacto y suben una revisión. Un paso con entrada nueva también sube solo una.
- [x] #2 Sin cambio ni avance la revisión se conserva. Una revisión obsoleta no toca held, incluido el caso de cancelación antes del primer tick.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
RuntimeSession::confirm_advance centraliza la confirmación: +1 revisión si cambia held o hay ticks ejecutados (cero ticks y cancelación inicial incluidos); runtime.input intacto. Evidencia: CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-bevy --test runtime_inspect627 -> 4 passed (supervisor reverificado). NOT_RUN: tests unitarios internos (no existen) e inyección asíncrona real de cancelación (misma rama executed==0 cubierta). Nota: el commit barre el diff de formato sin commitear de runtime_service.rs que ya estaba en el árbol (otra sesión); contenido semántico intacto.
<!-- SECTION:FINAL_SUMMARY:END -->
