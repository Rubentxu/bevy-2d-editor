---
id: TASK-65
title: 'Ruta PNG completa: importar imagen y asignarla a Sprite2D sin memorizar rutas'
status: Done
assignee: []
created_date: '2026-12-13T08:02:24Z'
updated_date: '2026-12-25T09:19:11Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 65000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido natural roto (inventario UX 2026-12-13, O1): importAssetFile/useAssetFiles.importFile existen pero ningun componente los invoca (AssetNavigator solo cuenta); el boton Import asset acepta .png pero descarta el fichero y abre el dialogo de fuentes externas (ProjectAssetBrowser.tsx:308,494); Sprite2D.asset es texto libre sin buscador (ComponentEditor.tsx:238). Evidencia: /tmp/ux-capability-inventory.md seccion 1-3.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Desde la GUI se puede importar un PNG y el asset queda en resources/ listo para asignar, con feedback de exito o error visible
- [x] #2 El campo asset de Sprite2D ofrece selector/buscador de assets existentes (sin teclear la ruta de memoria) y admite el valor tecleado
- [x] #3 Un id de asset inexistente muestra un aviso visible en la tarjeta del sprite (no solo magenta en canvas)
- [x] #4 Importar una fuente externa (Aseprite/LDtk/Tiled) sigue yendo al dialogo existente sin mezclar ambos flujos
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-13, TASK-65)**: entrada «Import image» en el AssetNavigator (dock izquierdo) sobre el servicio importAssetFile existente; el campo asset de Sprite2D pasa a selector SpriteAssetField con buscador sobre listAssetFiles manteniendo texto libre; aviso visible si el id no existe. El dialogo de fuentes externas no cambia (el input ya no promete .png).
- **Evidencia**: spec task65 en verde por UI real (importar por input de producto, asignar con selector, pixeles en canvas, persistencia guardar/recargar, dialogo externo intacto); regresion TASK-57 en verde; tsc/eslint/prettier limpios. CI 13/13 en PR #263 (flake F7 del gate TASK-42 en el primer intento, ajeno; verde al relanzar solo ese job).
- **Merge**: PR #263 squash `23ee9b5` en `origin/main`.
