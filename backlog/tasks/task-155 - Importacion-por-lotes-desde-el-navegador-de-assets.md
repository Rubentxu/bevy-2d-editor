---
id: TASK-155
title: Importacion por lotes desde el navegador de assets
status: Done
assignee: []
created_date: '2026-12-16T16:02:49Z'
updated_date: '2026-12-25T09:19:19Z'
labels:
  - ux
  - gui
  - import
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 155000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: SS5.9 (goldfish CORREGIR). Importar varios PNGs (p. ej. 7 de la demo) exige repetir el flujo por fichero. Alcance: seleccion multiple en el picker del navegador con una sola cola de importacion y feedback de progreso/error por fichero. Criterio: importar carpeta/seleccion de 3+ PNGs en una accion deja los 3 en el navegador.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Una accion importa >=3 ficheros y todos quedan en el navegador con feedback por fichero
- [ ] #2 Spec de import en verde
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrado 3c61880 + cableado PipelineK: input multiple en AssetNavigator con cola secuencial sobre importAssetFile existente (sin segundo importador), feedback por fichero (Pending/Importing/Imported/Failed: causa), progreso anunciado y refresh unico al final; un fallo no detiene la cola y no deja asset fantasma; textos de un solo fichero conservados literalmente. Verificacion SOLO: 2 passed bajo bld e2e (lote de 3 PNGs en Files con badge; lote mixto con corrupto en medio). Capturas /tmp/ux-fix-155/ verificadas. Declarado: ProjectAssetBrowser intacto (otra superficie); sin selector de carpeta (multiple cubre el AC de seleccion en una accion); regresion TASK-65/85 no ejecutada en la tarea -> cubierta en el gate final PipelineK.
<!-- SECTION:NOTES:END -->
