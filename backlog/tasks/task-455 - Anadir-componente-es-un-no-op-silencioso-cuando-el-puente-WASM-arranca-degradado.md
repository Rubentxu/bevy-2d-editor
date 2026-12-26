---
id: TASK-455
title: >-
  Anadir componente es un no-op silencioso cuando el puente WASM arranca
  degradado
status: Done
assignee: []
created_date: '2026-12-26T00:56:41Z'
updated_date: '2026-12-26T02:47:28Z'
labels:
  - area:frontend
  - clase:bug
  - fuente:curso-qa
dependencies: []
priority: medium
type: bug
ordinal: 455000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evidencia (QA del curso 2026-12-25, toma v04): con el arranque degradado (get_logic_graph con errores de polling en bucle), pulsar Add Component no anada nada y no muestra error: automatizacion satisfactoria sin efecto real. Debe bloquear la accion con error visible o reintentar el puente; nunca fingir exito. Registro E-014.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Con puente degradado, Add Component muestra error explicito y no muta el documento
- [x] #2 Recuperado el puente, la misma accion funciona sin recargar
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 92014dd (solo spec nueva). E-014 no reproduce como no-op silencioso en HEAD: en modo escena get_logic_graph ya no se llama en la ruta Add Component (0 llamadas medidas) y el puente degradado bloquea con error explicito y documento intacto byte a byte; con solo logic degradado la accion anade de verdad (TASK-459 degradacion localizada) verificada contra el documento. Recuperacion sin recargar fijada por la spec. Arranque natural degradado de la toma v04 no reproducido tal cual: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
