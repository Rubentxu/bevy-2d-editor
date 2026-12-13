---
id: TASK-75
title: 'Tilesets rotos end-to-end: create sin metadata.id y list con doble prefijo'
status: In Progress
assignee: []
created_date: '2026-12-13T11:34:19Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 75000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo de TASK-69 con evidencia E2E: (a) services/tilesets.ts createTileset envia JSON plano sin metadata.id y Rust save_tileset lo rechaza, el boton Create del panel nunca crea nada; (b) list_tilesets en Rust duplica el prefijo tilesets/tilesets/... y siempre devuelve vacio aunque save_tileset con JSON contractual si persiste. El badge del AssetNavigator y el panel leen la misma fuente defectuosa.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Crear un tileset desde el panel de tilesets lo persiste y aparece en el listado (verificado por UI)
- [ ] #2 list_tilesets devuelve las rutas reales sin doble prefijo y el contador del AssetNavigator coincide con el panel
- [ ] #3 Existe test o spec que cubre crear->listar tileset sin pasar por el bridge a mano
<!-- AC:END -->
