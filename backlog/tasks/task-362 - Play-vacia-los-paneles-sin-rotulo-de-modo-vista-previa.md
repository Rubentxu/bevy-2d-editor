---
id: TASK-362
title: Play vacia los paneles sin rotulo de modo vista previa
status: Done
assignee: []
created_date: '2026-12-24T19:38:57Z'
updated_date: '2026-12-25T09:19:51Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 362000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido real: pulsar Play deja Outline y Properties en blanco, el dock inferior desaparece y el lienzo queda a pantalla completa sin rotulo de modo; solo cambia el boton a Stop. Volver a editar funciona, pero el usuario no sabe que es una vista previa ni que se ha ocultado. Hay que senalizar el modo con un banner o etiqueta persistente (Vista previa / Preview) que explique que paneles se ocultan y como salir, visible tambien sin depender del boton Stop.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 En modo Play hay un rotulo visible y persistente que dice que es vista previa y como salir
- [x] #2 Al salir de Play los paneles vuelven a su estado anterior sin perder contexto
<!-- AC:END -->
