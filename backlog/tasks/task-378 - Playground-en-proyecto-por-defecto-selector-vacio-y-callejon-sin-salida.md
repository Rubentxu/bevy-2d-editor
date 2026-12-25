---
id: TASK-378
title: 'Playground en proyecto por defecto: selector vacio y callejon sin salida'
status: Done
assignee: []
created_date: '2026-12-24T22:16:09Z'
updated_date: '2026-12-25T09:19:52Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 378000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Re-auditoria UX final (punto 10): en un proyecto recien creado el selector Installed generator aparece vacio (placeholder tambien tras Reload generators) aunque el id gen.platformer.fragment viene pre-rellenado y no hay schema de parametros para el; completar un experimento exige instalar generadores fuera del flujo GUI. Esto contradice la sonda de TASK-371 donde la lista si traia gen.platformer.fragment (native v1.0.0): hay que averiguar por que la lista difiere segun el estado del proyecto/registro y dejar el flujo honesto en ambos casos: si el registro esta vacio, la UI dice de donde salen los generadores y como instalarlos (o que no hay ninguno instalado en este proyecto) y el id pre-rellenado obtiene su schema via describe si el builtin existe; si el builtin debe estar siempre, que la lista lo contenga.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 En proyecto por defecto el paso de generador o bien lista el builtin real con su schema, o bien dice visiblemente que no hay generadores instalados y como instalarlos
- [x] #2 El id pre-rellenado nunca queda sin schema ni sin explicacion
<!-- AC:END -->
