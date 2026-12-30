---
id: TASK-773
title: Comprobar el contorno horneado contra los contactos de juego
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:59Z'
updated_date: '2026-12-30T14:51:50Z'
labels:
  - estudios-2d
  - física
  - agent-first
dependencies:
  - TASK-772
references:
  - crates/editor-model/src/physics.rs
  - crates/gameplay-runtime/src/collision.rs
priority: high
ordinal: 773000
workflow_history:
  - at: '2026-12-29T10:46:00Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Un contorno visible no demuestra que la colisión del Player lo consuma.

Reutilizar TASK-223, TASK-613. Punto de entrada en crates/editor-model/src/physics.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Mostrar para una pieza cóncava el contacto observado y contrastarlo con el contorno visible en el mismo tick.
- [ ] #2 Repetir una cinta por runtime Rust y Player con una entrada en el hueco y otra sobre la pieza. Coinciden IDs, filtros y ticks de contacto.
- [ ] #3 Si el destino no consume la geometría, bloquear la afirmación de compatibilidad y mostrar el motivo. Demostrar al menos una forma compatible sin sustituir el contorno por su caja.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T04:57:42Z

---

Reserva mcode-goal en rama mcode/task-773 (worktree /var/tmp/mcode-773, base origin/main 968f989). Alcance AC1-3: contacto observado vs contorno horneado en mismo tick para pieza cóncava; cinta runtime Rust vs Player (hueco sin contacto, pieza con contacto, IDs/filtros/ticks iguales); bloqueo de compatibilidad si el destino no consume geometría, con al menos una forma compatible sin AABB. Dominio Rust: editor-model physics + gameplay-runtime collision; adaptadores existentes.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 88c9bc1c23bf tree 4bb0f72a1978; closed via scripts/backlog-close.mjs 2026-12-30. Integrada en origin/main: rebase limpio sobre e3281ac (d1694dd claim, ca9af4b feat physics baked-contour contact tape, 88c9bc1 fix clippy bool-assert); evidencia focal re-ejecutada sobre arbol rebasado: editor-model physics_authoring tape 3/3 + bounds_only 1/1 + fichero completo 44/44, editor-bevy physics_sensor_witness player_tape 1/1; gates bld quick SUCCESS y contracts SUCCESS con recibos validos para HEAD 88c9bc1c23bf09dfe65bbaa2f5e0db95d2d9cd90 treeKey 4bb0f72a197812d7b6326b29043f6f40e54a748e3522fdff396484b98a554796; lane opensandbox-provider-tests NOT_RUN 0/16 (sin TASK189_TEST_OPENSANDBOX_URL), nunca contada PASS
<!-- SECTION:FINAL_SUMMARY:END -->
