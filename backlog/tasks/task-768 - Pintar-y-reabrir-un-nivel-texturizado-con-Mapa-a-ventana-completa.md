---
id: TASK-768
title: Pintar y reabrir un nivel texturizado con Mapa a ventana completa
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:58Z'
updated_date: '2026-12-29T11:59:47Z'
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

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T11:59:47Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 1 de ejecucion del backlog importado; worktree aislado /var/tmp/mcode-768; no duplicar.

---
<!-- COMMENTS:END -->
