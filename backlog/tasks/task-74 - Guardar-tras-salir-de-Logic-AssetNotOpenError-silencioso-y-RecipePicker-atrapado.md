---
id: TASK-74
title: >-
  Guardar tras salir de Logic: AssetNotOpenError silencioso y RecipePicker
  atrapado
status: In Progress
assignee: []
created_date: '2026-12-13T08:40:04Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 74000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido UX (con caveat de estado degradado documentado en /tmp/ux-walkthrough.md): tras un ciclo por Logic, el modal de guardar no aparecio (pageerror AssetNotOpenError solo en consola) y el RecipePicker quedo atrapado en el dock Outline tras salir de Logic sin boton visible para volver. La persistencia en flujo limpio si esta probada (spec task41); esto cubre el round-trip Logic->escena.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Reproducir en flujo limpio el ciclo entrar/salir de Logic y guardar: el modal de guardar aparece y la persistencia se verifica tras recargar
- [ ] #2 Si el asset no esta abierto, el error se muestra en la UI (no solo pageerror en consola) conaccion de recuperacion
- [ ] #3 Salir de Logic devuelve los docks a su estado anterior sin paneles atrapados ni botones invisibles
<!-- AC:END -->
