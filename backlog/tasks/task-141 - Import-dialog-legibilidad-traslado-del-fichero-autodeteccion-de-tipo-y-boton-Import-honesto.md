---
id: TASK-141
title: >-
  Import dialog: legibilidad, traslado del fichero, autodeteccion de tipo y
  boton Import honesto
status: Done
assignee: []
created_date: '2026-12-16T13:26:22Z'
updated_date: '2026-12-25T09:19:17Z'
labels:
  - ux
  - gui
  - import
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 141000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Defectos TASK-137 (informe S2.6): D137-F (media) titulo y etiquetas en oscuro sobre azul marino ilegibles, controles nativos en blanco inconsistentes (37-import-dialog-open.png; raiz hermana de la palette TASK-130: hex fijo + token oscuro en light); D137-J (media) el fichero elegido en el navegador no se traslada al dialogo ('No file chosen'), el tipo no se autodetecta por extension (.tmj quedo en Aseprite), Import nace deshabilitado sin decir que falta, y aparece 'Reimport' sin contexto en primera importacion. Alcance: tokens del dialogo (superficie+texto juntos), traslado del File entre picker y dialogo, autodeteccion por extension, mensaje de requisitos junto a Import deshabilitado, Reimport solo con contexto. Verificar: importar el .tmj de la auditoria (/tmp/ux-audit-137/t137-map.tmj) llega a Queued sin re-elegir fichero ni tipo a mano; captura legible; specs de import en verde.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Titulo/etiquetas legibles y controles consistentes con el tema (AA)
- [x] #2 El fichero elegido en el navegador llega al dialogo y el tipo se autodetecta por extension
- [x] #3 Import deshabilitado explica que falta; Reimport ausente en primera importacion
- [x] #4 Specs de import en verde
<!-- AC:END -->

## Cierre (supervisor, 2026-12-16)
- Integrado: commit TASK-141 cherry-pick.
- Verificado en captura: dialogo legible, fichero trasladado, tipo Tiled autodetectado, hint 'Import needs: destination path', sin Reimport en primera importacion. Recorrido completo a Queued por UI.
