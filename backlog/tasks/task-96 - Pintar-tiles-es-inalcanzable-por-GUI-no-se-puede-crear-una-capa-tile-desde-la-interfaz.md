---
id: TASK-96
title: >-
  Pintar tiles es inalcanzable por GUI: no se puede crear una capa tile desde la
  interfaz
status: Done
assignee: []
created_date: '2026-12-14T11:26:11Z'
updated_date: '2026-12-25T09:19:20Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:feature
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: feature
ordinal: 96000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido UX ciclo 3 (B4/F7): pintar/borrar tiles no es alcanzable por GUI. El asset de nivel nuevo trae layers: [], el panel Layers no ofrece tipo tile, y el panel de tilesets no monta en authoring por la ruta del navegador (crear/listar tilesets si funciona, verificado con WASM fresco desde a1a4b51). Es una capacidad nuclear del editor (tiles) que hoy exige fixtures o edicion externa. Limitacion del recorrido: pintar sobre capa tile preexistente y su persistencia tras recarga no se ejercitaron porque ningun flujo GUI crea esa capa.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Desde la GUI se puede crear una capa de tipo tile en un nivel y verla en el panel Layers
- [x] #2 Con un tileset asignado se puede pintar y borrar al menos una celda desde la UI y el resultado persiste tras recargar
- [x] #3 El panel de tilesets monta en authoring por la ruta del navegador sin necesidad de fixtures
<!-- AC:END -->

## Evidence

Integrado en origin/main via PR #295 (squash 7e2a500): el panel de tilesets monta en authoring (Tools > Tileset Panel), crea tilesets y capas tile desde la GUI reutilizando el contrato de documento vigente, y pinta/borra celdas con persistencia tras recargar demostrada por UI real (gate task96-tiles-gui, puerto 5282). AC1 queda cumplido en la lista de capas del panel de tilesets y el contador Layers; la fila de la capa tile en el panel Layers de AssetAuthoringView la entrega TASK-98 (residuo registrado al cerrar el patron). Limitaciones declaradas: sin comando backend dedicado de creacion de capa tile (se reutiliza la mutacion de documento, igual que LayersPanel) y el dirty de asset no se activa tras pintar (el panel guarda tras pintar/borrar; undo del pintado comparte la raiz backend). CI del PR: 13/13 SUCCESS en solitario, tras endurecer tres helpers de specs frente al toggle+hover de 200ms de MenuDropdown (openEditMenu de TASK-92, focusMenuItem de TASK-42 F7, openMenu de TASK-96).
