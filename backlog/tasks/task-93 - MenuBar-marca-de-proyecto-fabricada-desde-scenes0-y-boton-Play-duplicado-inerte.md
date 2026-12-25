---
id: TASK-93
title: >-
  MenuBar: marca de proyecto fabricada desde scenes[0] y boton Play duplicado
  inerte
status: Done
assignee: []
created_date: '2026-12-14T11:26:00Z'
updated_date: '2026-12-25T09:19:14Z'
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
ordinal: 93000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido UX ciclo 3 (A2/F2 y A3/F8): la marca de MenuBar deriva scenes[0]?.name como proyecto (frontend/src/components/MenuBar.tsx:114); con Default Scene abierta mostro AlphaScene mientras la StatusBar ensenaba correctamente la escena abierta. Es la misma fabricacion retirada de StatusBar en TASK-88 (F8) porque el gateway no expone nombre de proyecto. Ademas hay dos play-btn/stop-btn en el DOM (MenuBar.tsx:266 y :317), uno inerte fuera de pantalla: no entra en tab order ni en el arbol de accesibilidad, pero rompe la unicidad del testid (count=2 incluso con :visible).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La marca de MenuBar no presenta el nombre de otra escena como proyecto: o muestra un dato real verificable o no se muestra
- [x] #2 Existe un unico control Play/Stop alcanzable por UI con testid unico en el DOM
- [x] #3 La regresion de MenuBar/menus focalizada queda en verde
<!-- AC:END -->

## Evidence

Integrado en origin/main via PR #294 (squash 76034c4): segmento de marca retirado (precedente TASK-88), grupo Run legado inerte eliminado dejando un unico control Play/Stop con testid unico; ModeContextBar intacta. CI del PR: 13/13 checks SUCCESS, incluido el gate dedicado task93-menubar-honesty (frontend/tests/task93-menubar-honesty.spec.ts) y la regresion focalizada de MenuBar/menus.
