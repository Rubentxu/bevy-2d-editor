---
id: TASK-97
title: >-
  Crear entidad con la tecla n deja el foco en BODY sin colocarlo en la nueva
  entidad
status: Done
assignee: []
created_date: '2026-12-14T11:26:15Z'
updated_date: '2026-12-25T09:19:20Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:feature
  - oleada:legacy
  - sin-hito
dependencies: []
priority: low
type: feature
ordinal: 97000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido UX ciclo 3 (B1/F9): el resto del journey solo-teclado pasa (crear con n, editar field-translation-x por Tab con outline visible 2px, Play/Stop por teclado con retencion de foco), pero tras crear con n el foco queda en BODY. El usuario de teclado debe navegar desde el principio para editar la entidad recien creada; la creacion por raton si deja contexto visible.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Tras crear una entidad con n, el foco queda en la nueva entidad (Hierarchy o su editor) de forma observable por UI
- [x] #2 El journey solo-teclado crear->editar->Play se completa sin perder el foco en ningun paso, verificado en un spec
<!-- AC:END -->

## Evidence

Integrado en origin/main via PR #292 (squash 18c2974): focusCreatedEntityRow sondea con rAF (max 120 frames) la fila nueva en Hierarchy y la enfoca salvo que el usuario ya este escribiendo. Gate dedicado task97-focus-after-create en verde dentro de la cohorte del PR (13 checks). Nota de integracion: en esta rama se endurecio ademas el helper openEditMenu del spec de TASK-92 (apertura asegurada frente al toggle+hover de 200ms de MenuDropdown, causa raiz de fallos repetidos del paso 25 en CI lento; verificado 3/3 en local). Residuo conocido y fuera de alcance: Escape desde el Inspector sigue perdiendo el foco (preexistente, anotado en el spec).
