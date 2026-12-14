---
id: TASK-96
title: >-
  Pintar tiles es inalcanzable por GUI: no se puede crear una capa tile desde la
  interfaz
status: In Progress
assignee: []
created_date: '2026-12-14T11:26:11Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 96000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido UX ciclo 3 (B4/F7): pintar/borrar tiles no es alcanzable por GUI. El asset de nivel nuevo trae layers: [], el panel Layers no ofrece tipo tile, y el panel de tilesets no monta en authoring por la ruta del navegador (crear/listar tilesets si funciona, verificado con WASM fresco desde a1a4b51). Es una capacidad nuclear del editor (tiles) que hoy exige fixtures o edicion externa. Limitacion del recorrido: pintar sobre capa tile preexistente y su persistencia tras recarga no se ejercitaron porque ningun flujo GUI crea esa capa.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Desde la GUI se puede crear una capa de tipo tile en un nivel y verla en el panel Layers
- [ ] #2 Con un tileset asignado se puede pintar y borrar al menos una celda desde la UI y el resultado persiste tras recargar
- [ ] #3 El panel de tilesets monta en authoring por la ruta del navegador sin necesidad de fixtures
<!-- AC:END -->
