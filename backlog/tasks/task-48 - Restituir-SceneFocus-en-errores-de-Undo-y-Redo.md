---
id: TASK-48
title: Restituir SceneFocus en errores de Undo y Redo
status: In Progress
assignee: []
created_date: '2026-12-12T23:24:09Z'
updated_date: '2026-12-13T02:08:08Z'
labels: []
dependencies: []
references:
  - crates/editor-bevy/src/scene_session.rs#undo
ordinal: 48000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
El editor nunca pierde la escena activa por un fallo de historial.

## Evidencia real requerida
Fallo inyectado de ApplyCommandFn + prueba de undo/redo nativa; un E2E real de recuperación de foco si el error cruza WASM.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-bevy/src/scene_session.rs#undo

Clave de migración: A01 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Una prueba Rust provoca error en undo y otra en redo; documento; foco e historial permanecen recuperables.
- [ ] #2 Undo/redo exitosos conservan su semántica y siguen reversibles desde UI.
- [ ] #3 El foco se restaura en todos los exits; también si el applier falla.
<!-- AC:END -->
