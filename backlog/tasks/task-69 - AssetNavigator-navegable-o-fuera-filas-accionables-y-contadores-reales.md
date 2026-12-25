---
id: TASK-69
title: 'AssetNavigator navegable o fuera: filas accionables y contadores reales'
status: Done
assignee: []
created_date: '2026-12-13T08:02:37Z'
updated_date: '2026-12-25T09:19:12Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 69000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Filas con aspecto de navegacion sin accion (AssetNavigator.tsx:53): clic en Files no lista nada y Tilesets/Primitives/Samples son count:0 literales (:85,93) haya o no datos. Engano inverso en menus: Schema Authoring y Project Asset Browser figuran disabled pero funcionan por otra ruta (menus.ts:292,316).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cada fila del AssetNavigator abre su coleccion real o desaparece; ningun contador muestra 0 falso si hay datos
- [x] #2 Schema Authoring y Project Asset Browser dejan de figurar disabled: enlazan a su ruta real (inspector/paleta)
- [x] #3 Las filas interactivas son botones reales con nombre accesible y testid estable
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-13, TASK-69)**: decision por fila contra colecciones reales — Scenes y Files expanden su lista inline (hooks useScenes/useAssetFiles), Scene Assets abre ProjectAssetBrowser (asset-authoring), Code abre el editor de codigo, Tilesets abre TilesetPanel con contador desde listTilesets(); Primitives y Samples eliminadas (sin coleccion en todo el frontend). Contadores sin literales: null hasta cargar. Las dos entradas de menu dejan de figurar disabled y enlazan a su ruta real; se quita el atajo falso Ctrl+P (dispara Play).
- **Evidencia**: spec task69 8/8 verde por UI (botones con nombre accesible, expansion por teclado, contadores contra bridge, menus abren superficies reales); tsc/eslint/prettier limpios. Integracion actualizo menu-controls.spec.ts (asertia disabled) a enabled en el mismo PR. CI 13/13 en PR #267.
- **Residuales**: dos bugs preexistentes rompen tilesets end-to-end (createTileset sin metadata.id rechazado por Rust; list_tilesets con doble prefijo tilesets/tilesets/) registrados como TASK-75; Schema Authoring sin entidad seleccionada aterriza frente al CTA del inspector (con entidad abre el panel, verificado).
- **Merge**: PR #267 squash (`8eabec2`) en `origin/main`.
