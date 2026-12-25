---
id: TASK-48
title: Restituir SceneFocus en errores de Undo y Redo
status: Done
assignee: []
created_date: '2026-12-12T23:24:09Z'
updated_date: '2026-12-25T09:19:01Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
references:
  - crates/editor-bevy/src/scene_session.rs#undo
type: task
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
- [x] #1 Una prueba Rust provoca error en undo y otra en redo; documento; foco e historial permanecen recuperables. *(Verificado: RED pre-fix con el applier real fallando (9 passed/2 failed, snapshot None tras el error); GREEN post-fix 11/11 incluyendo recuperacion funcional tras reparar el documento.)*
- [x] #2 Undo/redo exitosos conservan su semántica y siguen reversibles desde UI. *(Verificado: camino de exito identico (write-back -> mark_dirty -> Some); tests de exito existentes verdes; test exactly-once de libreria verde. Playwright no ejecutado por declaracion: cambio solo en camino de error, misma ruta que invocan los bindings WASM.)*
- [x] #3 El foco se restaura en todos los exits; también si el applier falla. *(Verificado: undo/redo capturan resultado, restauran foco incondicionalmente y propagan error despues; revision del fichero sin mas instancias del defecto — apply_command ya restauraba; swap_scene instala siempre su fase 2.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-48)**: fix minimo simetrico en undo/redo de scene_session.rs (+12/-4 produccion, +106 tests).
- **Evidencia**: RED 2 fallos -> GREEN scene_session_contract 11/11; test exactly-once verde; rustfmt limpio; CI 13/13 en PR #251 (incl. semilla del flake F7 ajeno, verde en rerun).
- **Residuales**: OperationLog::redo avanza el cursor antes de aplicar — un redo fallido impide reintento inmediato (recuperacion undo->redo documentada en test); follow-up recomendado fuera de esta tarea. swap_scene sin cambio (sin escape temprano, movimiento intencional).
- **Merge**: PR #251 squash `989f975` en `origin/main`; CI 13/13 pass.
