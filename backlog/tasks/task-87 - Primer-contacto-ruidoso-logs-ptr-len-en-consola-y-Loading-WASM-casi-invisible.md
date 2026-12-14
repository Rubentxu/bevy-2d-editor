---
id: TASK-87
title: 'Primer contacto ruidoso: logs ptr/len en consola y Loading WASM casi invisible'
status: In Progress
assignee: []
created_date: '2026-12-13T17:18:26Z'
labels:
  - ux
  - gui
dependencies: []
priority: low
ordinal: 87000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido usuario 2026-12-13: F2 la consola escupe [bridge] cmdView/evtView ptr=... len=... desde el arranque, visible sobre el trabajo del usuario nuevo. F9 el texto Loading WASM del lienzo tiene contraste casi nulo en frio (puede parecer roto). Sospecha sin reproducir limpiamente: doble saludo Welcome mas banner inferior de onboarding.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En arranque limpio la consola no muestra ruido ptr/len para el usuario (gate por nivel/dev o eliminacion, sin perder diagnostico util)
- [ ] #2 El estado de carga es legible (contraste suficiente) en frio y en caliente
- [ ] #3 Welcome y banner de onboarding no se solapan en doble saludo (o se documenta por que ambos existen)
<!-- AC:END -->
