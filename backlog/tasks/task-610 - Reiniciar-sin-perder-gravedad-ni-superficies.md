---
id: TASK-610
title: Reiniciar sin perder gravedad ni superficies
status: Done
assignee: []
created_date: '2026-12-27T20:15:19Z'
updated_date: '2026-12-27T20:43:04Z'
labels: []
dependencies: []
priority: high
ordinal: 610000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
L17-13 · Restaurar todos los componentes físicos de la captura inicial. Los ocho guiones de victoria dejan de funcionar tras R.
gameplay-runtime/src/match_state.rs
Una persona implementa en copia aislada. Otra reproduce el caso de aceptación. Conservar evidencia antes y después.
Antecedentes TASK-578, TASK-583, TASK-590
R17 · restart.patch y logs/reinicio.py. Contrastar la primera posición además del resultado final.
Fuente: Bevy-2D-R22-Rust.zip (L17-13), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Reproducir ocho pasos, reiniciar y ejecutar cada ruta produce 8 victorias y las mismas trazas que desde cero.
- [ ] #2 Conservar perfil, cuerpo, anclaje y colisionadores. Verificar actor en suelo, salto, restauración de semillas y dos reinicios consecutivos.
- [ ] #3 Ejecutar control sin gravedad y confirmar que R no reinicia el progreso de otras escenas.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
capture/restore en match_state.rs ahora incluye PlatformProfile/PlatformBody/PlatformCollider (actor y superficies), MovementOwner y EnemyOrigin (+5 campos en InitialEntity). Antes: R→0/8 victorias (perfil legacy sin gravedad); después 8/8 con trazas idénticas a correr desde cero (sonda play-scene campaña gravedad). Test durable restore_preserves_platform_physics... (rojo previo left: None) + control legacy sin perfil inventado; campaña 583 intacta. Verificado supervisor: gameplay-runtime 81/81. Commit 5491f4d (compartido con TASK-595 por carrera de índice, contenido íntegro, sin reescribir historial).
<!-- SECTION:FINAL_SUMMARY:END -->
