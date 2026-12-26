---
id: TASK-451
title: >-
  Warning de React duplicate key editor.Sprite2D al enlazar un Logic Binding en
  el inspector
status: Done
assignee: []
created_date: '2026-12-26T00:56:09Z'
updated_date: '2026-12-26T01:22:29Z'
labels:
  - area:frontend
  - clase:bug
  - fuente:curso-qa
dependencies: []
priority: high
type: bug
ordinal: 451000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evidencia (QA del curso 2026-12-26): al anadir un Logic Binding desde el inspector, la consola registra dos errores rojos: Encountered two children with the same key, 'editor.Sprite2D'. Keys should be unique. La lista de componentes renderiza el editor.Sprite2D dos veces sin key unica cuando monta LogicBindingSection. Puede provocar duplicados/omisiones de render. Registro E-017.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Anadir un Logic Binding no produce warnings en consola
- [x] #2 La lista de componentes mantiene keys unicas con y sin seccion de logica
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre a2cf968 (worker: spec focal 2 passed con consola sin warning en ambos casos y 27 vecinos en verde). Causa raiz demostrada con sonda: el documento tenia dos instancias editor.Sprite2D y el inspector claveaba por tipo; ahora componentRenderKey entidad:tipo:posicion estable, y dedupe por tipo solo en MultiInspector (proyeccion). La fila duplicada es real en el documento: no se elimina. AssetAuthoringView con el mismo patron queda fuera de alcance declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
