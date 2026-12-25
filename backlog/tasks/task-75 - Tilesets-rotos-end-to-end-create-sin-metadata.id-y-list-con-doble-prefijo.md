---
id: TASK-75
title: 'Tilesets rotos end-to-end: create sin metadata.id y list con doble prefijo'
status: Done
assignee: []
created_date: '2026-12-13T11:34:19Z'
updated_date: '2026-12-25T09:19:12Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 75000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo de TASK-69 con evidencia E2E: (a) services/tilesets.ts createTileset envia JSON plano sin metadata.id y Rust save_tileset lo rechaza, el boton Create del panel nunca crea nada; (b) list_tilesets en Rust duplica el prefijo tilesets/tilesets/... y siempre devuelve vacio aunque save_tileset con JSON contractual si persiste. El badge del AssetNavigator y el panel leen la misma fuente defectuosa.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Crear un tileset desde el panel de tilesets lo persiste y aparece en el listado (verificado por UI)
- [x] #2 list_tilesets devuelve las rutas reales sin doble prefijo y el contador del AssetNavigator coincide con el panel
- [x] #3 Existe test o spec que cubre crear->listar tileset sin pasar por el bridge a mano
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-13, TASK-75)**: cada bug en su unico punto. (a) El servicio createTileset acuña id seguro y envia la forma contractual TilesetAsset {metadata:{id,name,image_ref,tile_width,tile_height,columns,spacing,created_at}} que save_tileset exige (sin relajar Rust), devolviendo el id acuñado porque Rust devuelve la ruta. (b) list_tilesets ya no reconstruye tilesets/<listed>: listed_tileset_path usa textual lo ya prefijado y prefija una sola vez lo desnudo.
- **Evidencia**: cargo test -p editor-bevy tileset 3 passed (ruta sin duplicar, nombre desnudo, contrato vs forma plana); wasm build verde; spec task75 verde por UI real (dos tilesets creados solo desde el panel, list con metadatos, load por id, badge del AssetNavigator llega a 2). CI 13/13 en PR #271, tras corregir en el propio PR el helper bridgeTilesetCount del spec de TASK-69 (no awaitaba list_tilesets; verificado en local 13,4 s).
- **Residuales**: save/list son wasm32+OPFS; en nativo quedan helper y contrato, el camino OPFS real lo cubre el spec en navegador.
- **Merge**: PR #271 squash (`d2bb9a0`) en `origin/main`.
