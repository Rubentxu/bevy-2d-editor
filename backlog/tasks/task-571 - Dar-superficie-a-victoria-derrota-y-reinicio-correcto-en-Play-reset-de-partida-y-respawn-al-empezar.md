---
id: TASK-571
title: >-
  Dar superficie a victoria/derrota y reinicio correcto en Play: reset de
  partida y respawn al empezar
status: In Progress
assignee: []
created_date: '2026-12-27T10:25:28Z'
updated_date: '2026-12-27T10:39:18Z'
labels:
  - r15
  - lumi
  - mejora
dependencies: []
priority: high
ordinal: 571000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Iteracion LUMI-1 (TASK-557): tocar la meta con 3/3 y tocar al guardian no muestran banner/HUD/congelacion; inferido del codigo: el preview nunca llama reset_match_state (total_pickups queda 0, latch de victoria imposible alli). Stop->Play reanuda en la posicion de fin de partida en vez de respawnear (centroide identico, spawn distinto). Victoria/derrota/reinicio SI funcionan por play-scene (TASK-558: win/lose/playing/RESTART) pero no tienen superficie visible en GUI.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En Play GUI, ganar (3/3 en meta) y perder (contacto guardian) son observables: texto/HUD o congelacion nombrada
- [ ] #2 Stop->Play respawnea en el spawn con semillas restauradas
- [ ] #3 Paridad con play-scene: mismos estados terminales en ambas rutas (testigo cruzado)
<!-- AC:END -->
