---
id: TASK-458
title: El guard de borrado de escena sucia no aparece con una sola escena
status: Done
assignee: []
created_date: '2026-12-26T00:57:07Z'
updated_date: '2026-12-26T03:11:58Z'
labels:
  - area:frontend
  - clase:bug
  - fuente:curso-qa
dependencies: []
priority: low
type: bug
ordinal: 458000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evidencia (QA del curso 2026-12-25): con una unica escena abierta y cambios sin guardar, el guard de borrado no aparece al cerrar/borrar la escena. El protege-documento solo salta con dos o mas pestanas. Extender el guard al caso de escena unica. Registro E-006.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cerrar la unica escena sucia pide confirmacion
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre ad49129 (worker: spec focal verde Cancel/Discard/Save, regresiones 444 y 454 verdes). Con 1 escena el Delete estaba deshabilitado siempre y no habia via de descartar desde la UI; ahora la escena sucia abre el mismo UnsavedChangesDialog (Cancelar conserva, Descartar revierte in-place via binding discard_scene_changes, Guardar persiste) y la politica TASK-444 de cero escenas inalcanzable sigue intacta en limpia. Parche filtrado de hunks propios convivio con TASK-456 en el mismo archivo sin tocar sus cambios.
<!-- SECTION:FINAL_SUMMARY:END -->
