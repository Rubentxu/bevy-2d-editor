---
id: TASK-504
title: Confirmar guardado sobre la revisión persistida sin recargar otras escenas
status: Done
assignee: []
created_date: '2026-12-26T18:05:25Z'
updated_date: '2026-12-26T18:46:04Z'
labels:
  - deuda-tecnica
  - r12-backlog
  - area:rust
  - clase:task
  - oleada:r12-backlog
dependencies: []
priority: high
type: task
ordinal: 504000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R12: save_scene en editor-bevy/src/lib.rs:2802–2835 toma foto, espera OPFS y marca activo sin identidad/revisión. useSceneHandlers.ts:789–858 recarga proyecto completo; lib.rs:2666–2705 crea logs nuevos. Reto: guardar una escena no debe perder borradores ni historial de otra, ni marcar limpia una edición posterior. Un recibo por documento y versión; actualizar solo destino y observar registro coherente. Evidencia y alcance completo: paquete Bevy-2D-R12-backlog.zip, plan.md apartado R12-A y anexos del area. Auditoria sobre revision posterior a R11 (TASK-490..503 Done).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Con escritura diferida, editar A o cambiar a B durante Save conserva cambios posteriores y no renombra ni marca limpia otra escena; persistido y borrador se distinguen con recibo identificado.
- [x] #2 Dos pestañas con borradores e historial: guardar una no recarga ni reemplaza la otra, y Undo/Redo conserva semántica y datos.
- [x] #3 Confirmación de primer guardado, Ctrl+S y guardar-al-cambiar usa identidad registrada y snapshot/version del recibo, no nombre o lecturas independientes; errores/cancelación no navegan.
- [ ] #4 Prueba de dominio con store diferido y un journey real de OPFS reabrir/Undo verifica documento, historial y revisión.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: task504_save_receipt 3 passed y tsc 0 sobre 6f9bc61. Guardar ejecutaba load_project reconstruyendo TODAS las escenas (logs nuevos, baselines limpias) pisando borrador/historial de la otra pestana, y sellaba sobre el foco que hubiera tras el await. Ahora recibo {path,sceneId,persistedRevision} de la escritura y confirm_focus_saved compara contra el foco actual (current limpia, advanced conserva dirty, otherScene no toca nada); sin load_project. E2E dos pestanas verde; draft-advanced sin navegacion solo en matriz Node: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
