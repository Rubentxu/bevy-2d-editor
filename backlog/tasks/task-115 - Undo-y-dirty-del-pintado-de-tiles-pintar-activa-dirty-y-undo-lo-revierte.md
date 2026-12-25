---
id: TASK-115
title: 'Undo y dirty del pintado de tiles: pintar activa dirty y undo lo revierte'
status: Done
assignee: []
created_date: '2026-12-14T22:21:14Z'
updated_date: '2026-12-25T09:19:15Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-99
priority: high
type: task
ordinal: 115000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Limitacion 3 de TASK-96: paint_tile registra en el log y su llamada interna a set_asset_document_wasm resetea el log de sesion (crates/editor-bevy/src/lib.rs:996); el dirty de asset nunca se activa tras pintar (save deshabilitado 30s en E2E) y el panel guarda a la fuerza. Consecuencia probable: undo del pintado roto en backend. TASK-98 hereda el mismo camino.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Tras pintar por UI el asset queda dirty con guardar habilitado, sin guardado forzado desde el panel
- [x] #2 Undo por menu revierte el pintado y Redo lo reaplica, verificado en gate E2E por UI
- [x] #3 Regresiones task96 y task98 en verde; tests Rust del log afectados en verde si se toca el backend
<!-- AC:END -->

## Cierre (2026-12-15)

Causa raiz verificada: wasm_tile aplicaba PaintTile y confirmaba el documento con set_asset_document_wasm, que reemplazaba el foco con un log nuevo — dirty y undo quedaban vacios; el panel compensaba guardando a la fuerza. Tambien: el inverso al sobrescribir era un EraseTile lossy (perdia el tile anterior) y la lectura tras undo podia resucitar celdas desde el body cache. Fix en `0959b90` integrado como `dba0d81`: nucleo nativo set_asset_document que preserva el log para el mismo asset, inverso restaurador PaintTile al sobrescribir, carga desde el documento enfocado, y panel sin guardado forzado. Nuevo test de regresion crates/editor-bevy/tests/tile_paint_undo_dirty.rs (rojo antes, verde despues).

Evidencia: cargo test -p editor-model -p editor-bevy en verde (suites completas + regresion 2/2) en el worktree del worker y en main; focales task96 y task98 en verde (task96 fallo una vez por timeout de submit bajo carga paralela de workers y paso al reintento aislado: contencion documentada, no regresion — el flujo afectado es anterior al pintado).
