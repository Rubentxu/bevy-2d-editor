---
id: TASK-400
title: E2E en navegador de la ejecución playtest tras el corte sin Bevy (TASK-392)
status: In Progress
assignee: []
created_date: '2026-12-25T11:35:45Z'
updated_date: '2026-12-25T12:28:29Z'
labels:
  - testing
dependencies: []
priority: low
ordinal: 400000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Residual declarado de TASK-392: tras separar ejecucion de interpretacion con la feature playtest-execution, la paridad se verifico con tests por defecto (playtest 17, differential_contract 2) y compilacion wasm32, pero la ejecucion real en navegador no se corrio. Correr el recorrido playtest en navegador real (el que ya exista en la suite focal) y registrar resultado; si falla, causa raiz sin relajar aserciones.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Recorrido playtest en navegador ejecutado con salida literal en verde
- [ ] #2 Si no puede correrse, NOT_RUN con causa concreta y siguiente accion
<!-- AC:END -->
