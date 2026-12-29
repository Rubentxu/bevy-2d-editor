---
id: TASK-287
title: >-
  Pasaportes desde datos: effect/surfaces como campos y matriz generada pura
  desde JSON
status: Done
assignee: []
created_date: '2026-12-24T15:44:23Z'
updated_date: '2026-12-25T09:19:35Z'
labels:
  - audit-2026-12
  - architecture
  - area:architecture
  - clase:task
  - oleada:audit-2026-12
  - sin-hito
dependencies:
  - TASK-277
references:
  - docs/audit-2026-12-architecture.md
priority: medium
type: task
ordinal: 287000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Media 8: los pasaportes se derivan con tablas gigantes de match por strings (inventory.rs:1277,1513,1661: surfaces_of, effect_of, trait_contract copia firmas a mano) y scripts/generate-parity-matrix.py:84 (classify) re-clasifica por su cuenta con cross-check solo al regenerar. La fuente de verdad son ~700 líneas frágiles + un script (connascence de nombre/valor/significado). Llevar effect y surfaces como campos literales de cada CapabilityEntry y reducir el generador Python a renderizado puro del JSON golden.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 effect/surfaces viven en cada CapabilityEntry; sin tablas match por strings en inventory.rs
- [x] #2 La matriz se regenera solo desde el JSON (doble corrida, mismo md5) y capability_inventory/passport focales pasan
<!-- AC:END -->
