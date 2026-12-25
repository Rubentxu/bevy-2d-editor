---
id: TASK-117
title: 'Capas Auto/IntGrid: ruta GUI de creacion o retirada explicita del alcance'
status: Done
assignee: []
created_date: '2026-12-14T22:21:22Z'
updated_date: '2026-12-25T09:19:15Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-99
priority: medium
type: task
ordinal: 117000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
TASK-98 lista y renderiza capas Auto/IntGrid (probadas en Rust) pero sin E2E ni ruta GUI: TASK-96 no creo camino para crearlas desde la interfaz. Hoy son capacidad interna sin recorrido de usuario.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 O se crean capas auto e int-grid por GUI con gate E2E en verde (crear, ver en Layers, persistir)
- [ ] #2 O se retiran de lo expuesto por UI y de toda afirmacion de cobertura, con nota en la matriz
- [x] #3 Ninguna afirmacion del veredicto incluye Auto/IntGrid sin la evidencia anterior
<!-- AC:END -->

## Cierre (2026-12-16)

Via AC1 (sin cambio de contrato backend): el modelo ya soportaba Auto/IntGrid; el formulario de creacion de capas de TilesetPanel gana selector de tipo (tile por defecto, selector de fuente solo para auto) reutilizando el camino de TASK-96. Gate E2E nuevo (task117-autointgrid-layers) cableado como step bloqueante.

Bug de producto encontrado y corregido durante la verificacion: handleCreateLevelLayer construia el documento desde el prop assetDoc, que entre creaciones rapidas puede ir rezagado respecto al set+save anterior; la segunda creacion sobrescribia la primera (Layers 2 de 3 tras recargar, con la persistencia en memoria ya confirmada por bridge). Fix: lectura fresca del documento via refreshDoc() antes de mutar (`4df4b2e`). El spec espera ademas persistencia real por bridge antes de recargar.

Evidencia: focales task117 verdes 2/2 consecutivas tras el fix (cross-check por bridge listedCount=3); corrida PipelineK completa local SUCCESS sobre `4df4b2e` (run `4cb13f5b-640d-47c8-85f2-4738fca02d4d`, FULL_EXIT=0) con el step de TASK-117 en verde dentro de la cohorte. La fase 2 del worker murio por un 403 de infraestructura del subagente; la verificacion E2E se completo en el checkout principal (supervisor).
