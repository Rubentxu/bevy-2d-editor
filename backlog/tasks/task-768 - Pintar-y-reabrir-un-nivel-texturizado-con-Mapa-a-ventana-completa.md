---
id: TASK-768
title: Pintar y reabrir un nivel texturizado con Mapa a ventana completa
status: To Do
assignee: []
created_date: '2026-12-29T10:45:58Z'
labels:
  - estudios-2d
  - mapa
  - agent-first
dependencies: []
references:
  - frontend/src/components/TilesetPanel.tsx
  - frontend/src/components/TileCanvas.tsx
  - frontend/src/components/AssetAuthoringView.tsx
priority: high
ordinal: 768000
workflow_history:
  - at: '2026-12-29T10:45:58Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La prueba pintó celdas con una ruta de muestra. Hace falta demostrar identidad visual con una textura real.

Reutilizar TASK-96, TASK-115, TASK-116, TASK-140, TASK-564, TASK-696. Punto de entrada en frontend/src/components/TilesetPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Abrir desde el nivel, elegir tileset, capa y tile, pintar con Fit y borrar tras cambiar zoom. Mantener visibles selección, coordenadas, capas y regreso al recurso.
- [ ] #2 Usar asset.create_tile_layer, asset.paint_tile y asset.erase_tile sobre la misma referencia. Tras guardar y reabrir coinciden celdas, tile y capa con el recorrido visual.
- [ ] #3 Verificar en viewport la textura asimétrica, bordes y deshacer. Ausencia de imagen da diagnóstico distinguible del tile 0. No perder capas importadas.
<!-- AC:END -->
