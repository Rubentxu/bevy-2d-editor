---
id: TASK-89
title: >-
  Honestidad UI: StatusBar y menu Edit muertos, proxy IA sin campo, imagen sin
  borrar, tour desactualizado
status: Done
assignee: []
created_date: '2026-12-13T17:18:33Z'
updated_date: '2026-12-25T09:19:13Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: low
type: task
ordinal: 89000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Inventario+recorrido 2026-12-13: StatusBar con Rebuild/Open Build Output y menu Scene sin handlers (cierran sin hacer nada) y segmento Build que vuelve a Ready por temporizador. Menu Edit con Cut/Copy/Paste/Duplicate/Find disabled fijos sin pista ni backend (menus.ts:198-235). setProxyUrl con cero callers: el proxy IA no se puede corregir desde la GUI. delete_asset_file sin boton: importar una PNG equivocada no se puede deshacer. Tour/Welcome de 5 pasos sin PNG/clip/export y con rutas falsas (Project Asset Browser atribuido al left dock).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cada item de StatusBar y del menu Edit funciona contra una ruta real o desaparece; nada cierra sin hacer nada ni figura disabled permanente sin explicacion
- [x] #2 El panel IA expone la URL de proxy con el setter existente y un cambio surte efecto en la siguiente peticion
- [x] #3 Las filas de imagenes importadas tienen accion de borrado real con confirmacion si procede
- [x] #4 Tour/Welcome actualizado a los recorridos 2026 (importar-asignar, clip+marcador, exportar con avisos) sin rutas falsas
<!-- AC:END -->


## Notas de implementacion

- **Decision (2026-12-13, TASK-89)**: por item, segun la ruta real detras: Rebuild/Open Build Output de StatusBar y el dropdown Scene no tenian ningun caller en todo el arbol (retirados; el segmento Scene queda informativo); el segmento Build volvia a Ready por setTimeout(1500) sin estado real (temporizador eliminado; el segmento abre el modal real de Export Rust); Edit Cut/Copy/Paste/Duplicate/Find sin backend (retirados; quedan Undo/Redo/Delete reales). Cableados: campo de proxy IA en el panel (setProxyUrl real en ai-settings.ts, persistido en OPFS y releido por peticion) y borrado de imagen importada con confirmacion en dos pasos (delete_asset_file real). Tour/Welcome reescritos a los recorridos 2026 sin rutas falsas (Project Asset Browser ya no se atribuye al left dock; se deja de focar properties-panel, inexistente).
- **Evidencia**: spec task89 (5 passed, con persistencia del proxy tras reload via mock y borrado que desaparece de lista y registro); regresiones tutorial/tour/welcome (8 passed), menu-controls (3 passed). Specs menu-controls y tutorial-walkthrough ajustados solo donde afirmaban el estado deshonesto retirado. ai-panel-v2.spec preexistente roto en base (verificado con stash), ajeno.
- **Merge**: PR #284 squash (`b999001`) en `origin/main`, CI 13/13 tras relanzamiento por flake TASK-71.
