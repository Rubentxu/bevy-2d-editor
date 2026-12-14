---
id: TASK-115
title: 'Undo y dirty del pintado de tiles: pintar activa dirty y undo lo revierte'
status: To Do
assignee: []
created_date: '2026-12-14T22:21:14Z'
labels:
  - ux
  - gui
dependencies:
  - TASK-99
priority: high
ordinal: 115000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Limitacion 3 de TASK-96: paint_tile registra en el log y su llamada interna a set_asset_document_wasm resetea el log de sesion (crates/editor-bevy/src/lib.rs:996); el dirty de asset nunca se activa tras pintar (save deshabilitado 30s en E2E) y el panel guarda a la fuerza. Consecuencia probable: undo del pintado roto en backend. TASK-98 hereda el mismo camino.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Tras pintar por UI el asset queda dirty con guardar habilitado, sin guardado forzado desde el panel
- [ ] #2 Undo por menu revierte el pintado y Redo lo reaplica, verificado en gate E2E por UI
- [ ] #3 Regresiones task96 y task98 en verde; tests Rust del log afectados en verde si se toca el backend
<!-- AC:END -->
