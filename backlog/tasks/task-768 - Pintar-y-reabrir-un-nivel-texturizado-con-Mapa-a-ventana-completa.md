---
id: TASK-768
title: Pintar y reabrir un nivel texturizado con Mapa a ventana completa
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:58Z'
updated_date: '2026-12-29T12:37:59Z'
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
- [x] #1 Abrir desde el nivel, elegir tileset, capa y tile, pintar con Fit y borrar tras cambiar zoom. Mantener visibles selección, coordenadas, capas y regreso al recurso.
- [x] #2 Usar asset.create_tile_layer, asset.paint_tile y asset.erase_tile sobre la misma referencia. Tras guardar y reabrir coinciden celdas, tile y capa con el recorrido visual.
- [x] #3 Verificar en viewport la textura asimétrica, bordes y deshacer. Ausencia de imagen da diagnóstico distinguible del tile 0. No perder capas importadas.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre TASK-768. Worker commit 7191c5d; fusionada con TASK-758 en 437adcc (conflictos resueltos en frontend/playwright.full.config.ts, tools/pipeline-inventory/inventory.test.mjs pin union full 194 y budget-baseline.json counts 284/284, configs 87, configsUnreferenced 72) e integrada en main 2e61183. Incluye create_tile_layer WASM/bridge sobre AssetCommand::CreateTileLayer, TileCanvas con textura OPFS real/grid/diagnostico, MapStudioPanel ventana completa desde AssetAuthoringView, spec focal en w800. Verificacion independiente supervisora en /var/tmp/mcode-integ-768: cargo test -p editor-bevy --test tile_paint_undo_dirty --locked = 4 passed, 0 failed; npx playwright test --config=playwright.task768.config.ts --workers=1 = 2 passed (41.7s) sobre el arbol fusionado; orphans/inventory/budget PASS. Worker reporto tsc 0, eslint-ratchet new=0, regresion tile specs 4/4, puerto 53768 limpio. inventory.test.mjs: 2 fallos preexistentes TASK-516 (colision symlink /tmp ajena). Limites: gates globales quick/full/release y CLI asset.create_tile_layer NOT_RUN en esta tarea.
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T11:59:47Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 1 de ejecucion del backlog importado; worktree aislado /var/tmp/mcode-768; no duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Mapa a ventana completa con textura real OPFS, grid/bordes, diagnostico de imagen ausente, pintado/borrado/zoom/deshacer y persistencia reabierta; create_tile_layer en Rust/bridge y spec focal en w800; verificado Rust 4/4 y Playwright 2/2 en arbol fusionado, integrado en main 2e61183.
<!-- SECTION:FINAL_SUMMARY:END -->
