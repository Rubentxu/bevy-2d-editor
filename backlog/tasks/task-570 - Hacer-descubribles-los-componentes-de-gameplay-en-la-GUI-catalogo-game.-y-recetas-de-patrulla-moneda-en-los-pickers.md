---
id: TASK-570
title: >-
  Hacer descubribles los componentes de gameplay en la GUI: catalogo game.* y
  recetas de patrulla/moneda en los pickers
status: In Progress
assignee: []
created_date: '2026-12-27T10:25:20Z'
updated_date: '2026-12-27T10:26:10Z'
labels:
  - r15
  - lumi
  - mejora
dependencies: []
priority: high
ordinal: 570000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Iteracion LUMI-1 (TASK-557/558): en proyecto vacio, buscar patrol/collision/health/player/goal/pickup en Add Component da 'No matches' (solo editor.Sprite2D/Transform2D/Locked/LogicBinding/Name/Visible); el picker de Logic Binding solo ofrece health_damage/platformer_jump/proximity_trigger (la receta coin existe en Rust sin ofrecerse). Los schemas game.PlayerController/game.EnemyPatrol existen solo si el autor conoce los ids exactos (oraculo externo). Tambien SDK: listComponentSchemas no muestra game.* (H2 de TASK-558). Propuesta: catalogo de componentes de gameplay del kit instalable visible en picker GUI y en SDK listComponentSchemas, con recetas de patrulla y moneda ofrecidas; los marcadores de partida dejan de depender solo del nombre exacto Pickup/Enemy/Goal (H1) o la GUI nombra esa exigencia al crearlos.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En proyecto vacio, un creador encuentra patrol/colision/meta/moneda por controles visibles sin conocer ids exactos
- [ ] #2 La misma exigencia de marcadores (tipada o de nombre) se nombra en GUI y SDK, sin oraculos externos
- [ ] #3 Intento puro de TASK-557 repetido: patrulla y binding de jugador alcanzables sin schemas inventados a mano
<!-- AC:END -->
