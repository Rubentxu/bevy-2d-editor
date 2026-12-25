---
id: TASK-74
title: >-
  Guardar tras salir de Logic: AssetNotOpenError silencioso y RecipePicker
  atrapado
status: Done
assignee: []
created_date: '2026-12-13T08:40:04Z'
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
ordinal: 74000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido UX (con caveat de estado degradado documentado en /tmp/ux-walkthrough.md): tras un ciclo por Logic, el modal de guardar no aparecio (pageerror AssetNotOpenError solo en consola) y el RecipePicker quedo atrapado en el dock Outline tras salir de Logic sin boton visible para volver. La persistencia en flujo limpio si esta probada (spec task41); esto cubre el round-trip Logic->escena.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Reproducir en flujo limpio el ciclo entrar/salir de Logic y guardar: el modal de guardar aparece y la persistencia se verifica tras recargar
- [x] #2 Si el asset no esta abierto, el error se muestra en la UI (no solo pageerror en consola) conaccion de recuperacion
- [x] #3 Salir de Logic devuelve los docks a su estado anterior sin paneles atrapados ni botones invisibles
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-13, TASK-74)**: reproducido en rojo en flujo limpio (3 tests) antes de tocar producto; no era solo el caveat de estado degradado. Causas: (1) AppShell enrutaba Save a handleAssetSave para todo modo != scene, y en Logic save_scene_asset devuelve «No asset open»; ahora el saver de asset solo va en asset-authoring y en Logic se abre el modal de escena con peticion guardada de vuelta a scene. (2) handleAssetSave sin try/catch dejaba el AssetNotOpenError como pageerror; ahora toast visible con causa y recuperacion (abrir asset o Back to Scene). (3) ModeContextBar no renderizaba accion en Logic: boton Back visible tambien en Logic; el RecipePicker si se desmontaba al salir, lo atrapado era la ausencia de salida visible.
- **Evidencia**: spec task74 RED 3 failed -> 3 passed por UI real (ciclo Logic->Back->Save->recarga->Load con persistencia, Save dentro de Logic con modal, error visible con recuperacion provocando el cierre por el puente real close_scene_asset documentado en cabecera, docks restaurados); tsc/eslint/prettier limpios. CI 13/13 en PR #272.
- **Residuales**: la provocacion de «guardar sin asset abierto» usa el puente (por UI pura no se alcanza ese estado); task41-canonical-game falla en base limpia tanto con como sin este cambio (linea 277, Stop espera Scene y recibe Logic), registrado como TASK-77.
- **Merge**: PR #272 squash (`6f2ab24`) en `origin/main`.
