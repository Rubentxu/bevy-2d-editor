---
id: TASK-98
title: La fila de capa tile no aparece en el panel Layers de AssetAuthoringView
status: In Progress
assignee: []
created_date: '2026-12-14T14:35:56Z'
labels:
  - ux
  - gui
dependencies:
  - TASK-96
priority: medium
ordinal: 98000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Residuo de TASK-96 (limitacion 2): tras crear una capa tile desde la GUI, el panel Layers de AssetAuthoringView no muestra su fila. Causa en dos capas: el listado backend list_scene_instance_layers_wasm omite los kinds Tile/Auto/IntGrid (crates/editor-bevy/src/wasm_layer.rs) y la vista no renderiza filas tile. La capa si existe: se ve en la lista del panel de tilesets y en el contador de la pestana Layers (verificado en TASK-96).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 La capa tile creada desde la GUI aparece como fila en el panel Layers de AssetAuthoringView con nombre y tipo visibles
- [ ] #2 Seleccionar la fila tile muestra estado real sin controles inertes: o enlaza al panel de tilesets o es honestamente de solo lectura
- [ ] #3 La regresion focalizada de Layers/authoring y el gate dedicado quedan en verde
<!-- AC:END -->
