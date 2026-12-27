---
id: TASK-576
title: Resolver una sola vez el movimiento de cada actor en Play y simulación
status: Done
assignee: []
created_date: '2026-12-27T14:54:26Z'
updated_date: '2026-12-27T21:07:32Z'
labels: []
dependencies: []
priority: high
ordinal: 576000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-02 · La ruta LogicBinding recibe Velocity y la de PlayerController aplica impulso. Evitar doble movimiento sin romper escenas previas.
gameplay-runtime y preview_runtime.rs. Reserva exclusiva del orden de sistemas.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-147, TASK-190, TASK-203, TASK-452, TASK-555
Trazas por tick, repetición y prueba de pulso sub-frame. Ejecutar explícitamente las pruebas ignoradas pertinentes.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-02), integración 2026-12-27 sobre a896843.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Caracterizar jugador, lógica, ambos y ninguno. Elegir propietario explícito por actor. Ante ambigüedad pedir resolución antes de exportar, sin aplicar dos integradores.
- [x] #2 Compartir entrada de acciones y paso fijo. Preservar tick y semántica legacy para jugadores existentes. Cambio de modo o reinicio limpia entradas y acumulador.
- [x] #3 Prueba con orden de registro alterado y 30/60/144 FPS produce un efecto por pulso y no depende del render. Mantener TASK-555 y Forest sin reescribir sus expectativas.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-27T21:07:31Z

---

Reconciliación TASK-608 (2026-12-27): casillas marcadas = rerun de cierre declarado + commit ancestro + artefacto en HEAD; re-verificación en la revisión actual NOT_RUN. AC1 sin marcar: EnemyPatrol sin gate y gate no cableado en el crate de export (residuo declarado). Tangenciales: TASK-600/611/612.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
MovementOwner explícito (PlayerController/Logic) con Err(MovementAmbiguity) ante ambos-sin-resolver; runtime integra una sola ruta y preview publica AmbiguousMovementActors. MovementClock fijo 1/60 compartido (tick legacy 0.1=6 pasos), latch just_pressed (pulso sub-frame: un impulso), clear_movement_inputs en reset/restore/modo. Verificado por supervisor: gameplay-runtime 54/54, task576 tests 5/5, TASK-555 10/10, forest 5/5, ignoradas harness 5/5. Commit 1f926a10. Residuo declarado: EnemyPatrol sin gate de propietario y cableado del gate en el crate de export (consumidores PG-04/06) fuera de la reserva de esta tarea.
<!-- SECTION:FINAL_SUMMARY:END -->
