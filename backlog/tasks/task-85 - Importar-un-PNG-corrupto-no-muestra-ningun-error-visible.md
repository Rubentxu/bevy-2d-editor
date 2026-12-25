---
id: TASK-85
title: Importar un PNG corrupto no muestra ningun error visible
status: Done
assignee: []
created_date: '2026-12-13T17:18:10Z'
updated_date: '2026-12-25T09:19:13Z'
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
ordinal: 85000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido usuario 2026-12-13 (F1): AssetNavigator > Import image con bytes no-PNG deja import-image-error, import-image-status y toasts vacios: la importacion parece exitosa con basura y el fallo llega lejos como sprite magenta. importAssetFile solo lanza si el puente devuelve ok:false, sin validar decodificacion (services/asset-files.ts:73); la UI solo pinta status/error ante excepcion (AssetNavigator.tsx:251,277,309).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Importar un fichero corrupto/no-imagen muestra error visible con causa en el propio AssetNavigator y no deja asset fantasma usable
- [x] #2 Importar un PNG valido sigue funcionando de punta a punta (regresion de la ruta TASK-65)
<!-- AC:END -->


## Notas de implementacion

- **Merge**: PR #279 squash (`a02614a`) en `origin/main`. CI 13/13 tras rebase sobre el arreglo de TASK-90 (#283). Spec task85 (2 passed: corrupto visible sin fantasma, valido de punta a punta) y regresion task65 verde. Causa raiz: el puente solo validaba el MIME declarado y guardaba bytes sin decodificar.
