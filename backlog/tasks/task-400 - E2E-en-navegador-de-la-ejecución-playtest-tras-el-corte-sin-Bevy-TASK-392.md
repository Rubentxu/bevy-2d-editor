---
id: TASK-400
title: E2E en navegador de la ejecución playtest tras el corte sin Bevy (TASK-392)
status: Done
assignee: []
created_date: '2026-12-25T11:35:45Z'
updated_date: '2026-12-25T12:30:42Z'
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
- [x] #1 Recorrido playtest en navegador ejecutado con salida literal en verde
- [x] #2 Si no puede correrse, NOT_RUN con causa concreta y siguiente accion
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision rerun en verde: task369-playground-replay 1 passed (verify intacto, divergencia tick1 diagnosticada por StableId ent-player, visor renderiza) sobre el wasm post-TASK-392 (playtest sin cambios desde el corte). Lane WebMCP NOT_RUN honesto: binario Chrome 151 (chromium-1234) ausente en esta maquina, sin sustitucion; siguiente accion = instalar el build fijado o CHROME_151_PATH. Sin cambios de codigo.
<!-- SECTION:FINAL_SUMMARY:END -->
