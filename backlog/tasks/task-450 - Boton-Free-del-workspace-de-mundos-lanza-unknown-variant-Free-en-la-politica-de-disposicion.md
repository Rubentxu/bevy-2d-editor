---
id: TASK-450
title: >-
  Boton Free del workspace de mundos lanza unknown variant Free en la politica
  de disposicion
status: Done
assignee: []
created_date: '2026-12-26T00:56:00Z'
updated_date: '2026-12-26T01:12:56Z'
labels:
  - area:frontend
  - clase:bug
  - fuente:curso-qa
dependencies: []
priority: high
type: bug
ordinal: 450000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evidencia (QA del curso 2026-12-26): al pulsar el boton de disposicion Free en el workspace de mundos, banner rojo: Failed to set layout policy: Invalid policy JSON: unknown variant `Free`; expected one of `free`, `grid`, `horizontal`, `vertical`, `custom`. El boton serializa el variante capitalizado; el backend espera minusculas. La politica por defecto del documento ya es Free y no dispara el error; falla solo al re-aplicarla. Grid/H/V funcionan. Registro completo: registro del curso de formacion, E-019.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Pulsar Free no muestra banner de error y la politica queda aplicada
- [x] #2 Las 4 politicas aceptan y aplican sin error desde los botones
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tipo LayoutPolicy en minusculas wire y enum Rust rename_all snake_case coinciden, tsc 0 sobre 2efd291 (worker: spec focal 1 passed Free/Grid/H/V sin banner, regresion worlds 11 passed). Fuente unica: el tipo TS; nota honesta del worker: por inspeccion los cuatro literales eran PascalCase (el reporte del curso solo vio fallar Free). Variante custom sin boton: fuera de alcance declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
