---
id: TASK-687
title: Retirar LocalId y LayerId obsoletos de scene_asset
status: Done
assignee: []
created_date: '2026-12-28T12:42:25Z'
updated_date: '2026-12-28T13:31:09Z'
labels:
  - editor-bevy
  - r25
  - r25-17
dependencies: []
priority: low
ordinal: 687000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-17 · crates/editor-bevy/src/scene_asset.rs:9,25 conserva LocalId y LayerId obsoletos desde 0.87.0; scene_instance.rs:19 silencia el aviso. Usar SceneAssetLocalId y LayerId canónicos internamente.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Se usan SceneAssetLocalId y LayerId canónicos internamente manteniendo las rutas públicas durante la transición.
- [x] #2 Compilan consumidor antiguo y nuevo sin confundir el identificador de asset con LocalId de entidad.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
scene_asset reexporta los canónicos editor_model::ids::{SceneAssetLocalId, LayerId}; LocalId queda como alias deprecated since 0.87.0 con advertencia de no confundirlo con el LocalId de entidad; consumidores internos migrados al canónico. Evidencia: tests scene_asset 8 passed y cargo check -p editor-bevy reverificados por el supervisor. Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
