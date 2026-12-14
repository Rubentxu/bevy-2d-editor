---
id: TASK-97
title: >-
  Crear entidad con la tecla n deja el foco en BODY sin colocarlo en la nueva
  entidad
status: In Progress
assignee: []
created_date: '2026-12-14T11:26:15Z'
labels:
  - ux
  - gui
dependencies: []
priority: low
ordinal: 97000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido UX ciclo 3 (B1/F9): el resto del journey solo-teclado pasa (crear con n, editar field-translation-x por Tab con outline visible 2px, Play/Stop por teclado con retencion de foco), pero tras crear con n el foco queda en BODY. El usuario de teclado debe navegar desde el principio para editar la entidad recien creada; la creacion por raton si deja contexto visible.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Tras crear una entidad con n, el foco queda en la nueva entidad (Hierarchy o su editor) de forma observable por UI
- [ ] #2 El journey solo-teclado crear->editar->Play se completa sin perder el foco en ningun paso, verificado en un spec
<!-- AC:END -->
