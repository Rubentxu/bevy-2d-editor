---
id: TASK-65
title: 'Ruta PNG completa: importar imagen y asignarla a Sprite2D sin memorizar rutas'
status: In Progress
assignee: []
created_date: '2026-12-13T08:02:24Z'
updated_date: '2026-12-13T08:03:04Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 65000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido natural roto (inventario UX 2026-12-13, O1): importAssetFile/useAssetFiles.importFile existen pero ningun componente los invoca (AssetNavigator solo cuenta); el boton Import asset acepta .png pero descarta el fichero y abre el dialogo de fuentes externas (ProjectAssetBrowser.tsx:308,494); Sprite2D.asset es texto libre sin buscador (ComponentEditor.tsx:238). Evidencia: /tmp/ux-capability-inventory.md seccion 1-3.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Desde la GUI se puede importar un PNG y el asset queda en resources/ listo para asignar, con feedback de exito o error visible
- [ ] #2 El campo asset de Sprite2D ofrece selector/buscador de assets existentes (sin teclear la ruta de memoria) y admite el valor tecleado
- [ ] #3 Un id de asset inexistente muestra un aviso visible en la tarjeta del sprite (no solo magenta en canvas)
- [ ] #4 Importar una fuente externa (Aseprite/LDtk/Tiled) sigue yendo al dialogo existente sin mezclar ambos flujos
<!-- AC:END -->
