---
id: TASK-452
title: >-
  Demo-Plataformas: el salto no funciona porque el sensor key_pressed va sin
  tecla
status: Done
assignee: []
created_date: '2026-12-26T00:56:17Z'
updated_date: '2026-12-26T02:24:40Z'
labels:
  - area:frontend
  - clase:bug
  - fuente:curso-qa
dependencies: []
priority: high
type: bug
ordinal: 452000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evidencia (QA del curso 2026-12-26): el jugador de la demo no salta en play; el LogicBinding del salto resuelve a un sensor.key_pressed cuyo campo Key esta vacio. Cablear Space en el fixture de la demo (o valor por defecto en la receta platformer_jump). El curso lo ensena como leccion (fijar la tecla a mano), pero la demo oficial deberia saltar. Registro E-016.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 En la demo, mantener Space o ArrowUp en play eleva al jugador
- [x] #2 El sensor de la receta platformer_jump trae tecla por defecto
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 9169f49 y spec Play real verde citado por el worker. Hallazgo honesto: Space ya funcionaba de fabrica en el arbol actual (el Key vacio de la QA no se reproduce; origen probable OPFS persistido, declarado); el hueco real era ArrowUp sin sensor, corregido en la receta (ambas copias) destapando un segundo defecto en GateEvaluator que sombreaba la segunda fuente disparada — corregido en la capa duena con fallback. Saltan Space y ArrowUp verificados por centroide en navegador.
<!-- SECTION:FINAL_SUMMARY:END -->
