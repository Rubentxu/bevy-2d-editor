---
id: TASK-98
title: La fila de capa tile no aparece en el panel Layers de AssetAuthoringView
status: Done
assignee: []
created_date: '2026-12-14T14:35:56Z'
updated_date: '2026-12-25T09:19:14Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-96
priority: medium
type: task
ordinal: 98000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Residuo de TASK-96 (limitacion 2): tras crear una capa tile desde la GUI, el panel Layers de AssetAuthoringView no muestra su fila. Causa en dos capas: el listado backend list_scene_instance_layers_wasm omite los kinds Tile/Auto/IntGrid (crates/editor-bevy/src/wasm_layer.rs) y la vista no renderiza filas tile. La capa si existe: se ve en la lista del panel de tilesets y en el contador de la pestana Layers (verificado en TASK-96).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La capa tile creada desde la GUI aparece como fila en el panel Layers de AssetAuthoringView con nombre y tipo visibles
- [x] #2 Seleccionar la fila tile muestra estado real sin controles inertes: o enlaza al panel de tilesets o es honestamente de solo lectura
- [x] #3 La regresion focalizada de Layers/authoring y el gate dedicado quedan en verde
<!-- AC:END -->

## Evidence

Integrado en origin/main via PR #296 (squash 47c78f6): list_scene_instance_layers_wasm incluye filas Tile/Auto/IntGrid con kind, tile_count y tileset_id (3 tests Rust nuevos en verde); AssetAuthoringView renderiza la fila tile seleccionable con detalle de solo lectura honesto (badge read-only, sin Delete inerte). Gate dedicado task98-layers-tile-row (puerto 5283) en verde dentro de la cohorte del PR (13/13 checks), con regresion del gate TASK-96 en verde. Incluye endurecimientos de specs en la misma rama: helpers de apertura de menus (TASK-92/71/96/98) frente al toggle+hover de 200ms de MenuDropdown, reintento de submit en renames de TASK-94 y espera de foco en TASK-42/F3, mas cargo fmt y prettier. Limitaciones declaradas: la fila se afirma tras recargar/reabrir (la prop document no se refresca al crear desde el TilesetPanel, hallazgo preexistente de TASK-96) y Auto/IntGrid sin E2E propio (sin ruta GUI en TASK-96).
