---
id: TASK-568
title: Validar cámara, HUD y transiciones del bosque
status: Done
assignee: []
created_date: '2026-12-27T08:59:10Z'
updated_date: '2026-12-27T11:53:57Z'
labels:
  - r15
  - lumi
dependencies: []
priority: medium
ordinal: 568000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[LUMI-14|] Propuesta R15 LUMI (paquete Bevy-2D-R15-LUMI-backlog.zip, /tmp/r15/tarjetas.md#LUMI-14; objetivo en /tmp/r15/objetivo.md, encaje en /tmp/r15/encaje.md). Antecedentes TASK-201, TASK-215, TASK-219, TASK-225, TASK-226 · GAME-14, GAME-15, GAME-16, GAME-17 Descubrir capacidad real de cámara y HUD. Medir bordes, lectura, cambio de nivel y puntuación persistida antes de proponer nuevas superficies. Exploración posterior, un recorrido por activación. - [ ] Seleccionar un objetivo observable y dos rutas aplicables. - [ ] Probar un incremento jugable y registrar el primer límite. Dividir antes de promover si abarca más de una entrega. Decisión documentada con coste y evidencia del recorrido.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Seleccionar un objetivo observable y dos rutas aplicables.
- [ ] #2 Probar un incremento jugable y registrar el primer límite. Dividir antes de promover si abarca más de una entrega.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: play_camera_follow verde sobre 2bcb47f. Antes no existia follow: camara desnuda en origen estatica. Ahora follow_player_camera centra al jugador en Play y restaura el origen autorado en Edit; HUD de TASK-571 reutilizado sin duplicar (contador y derrota observables en spec GUI real). Sin zonas que cruzar (escena unica): hueco nombrado para la campaña LUMI-15, declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
