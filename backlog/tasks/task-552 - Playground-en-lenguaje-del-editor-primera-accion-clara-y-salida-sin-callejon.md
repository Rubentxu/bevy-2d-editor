---
id: TASK-552
title: 'Playground en lenguaje del editor: primera accion clara y salida sin callejon'
status: Done
assignee: []
created_date: '2026-12-26T20:40:11Z'
updated_date: '2026-12-26T22:09:36Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 552000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoria UX (/tmp/ux-audit-2 shot 20): el panel recibe con jerga (discover/experiment/publish...) y 'No generators installed... no generator install control' sin camino en GUI. La honestidad es declarada; falta lenguaje familiar y siguiente accion visible dentro de lo que la GUI puede ofrecer hoy (sin inventar instalacion GUI si el backend no la expone: nombrar el limite con el paso exacto).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El panel abre con objetivo en lenguaje familiar y primera accion concreta
- [x] #2 Sin generadores, el estado vacio dice que falta y el paso exacto para obtenerlo, sin terminos internos
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre b04cda9. El Playground abria con la cadena interna de jerga y sin salida cuando no habia generadores. Ahora objetivo en lenguaje del editor, primera accion concreta y estado sin generadores con el paso exacto verificado en el repo; sin inventar instalador GUI. Spec + regresion del panel segun worker.
<!-- SECTION:FINAL_SUMMARY:END -->
