---
id: TASK-541
title: Undo/Redo habilitados segun historial real de escena y etiquetas por dominio
status: Done
assignee: []
created_date: '2026-12-26T20:38:36Z'
updated_date: '2026-12-26T21:26:27Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 541000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoria UX (/tmp/ux-audit-1 shots 19-20): Undo/Redo siempre habilitados (toast de fallo al inicio), dos 'Undo' de distinto dominio sin distinguir, dirty tras deshacer al origen ambiguo. El historial de escena existe; falta exponer su estado.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Sin historial, Undo/Redo aparecen deshabilitados (sin toast de fallo evitable)
- [x] #2 Cada Undo nombra su dominio (escena vs logica/grafo) en tooltip/etiqueta
- [x] #3 Al volver al estado guardado el dirty se refleja en la comparacion de estado, no en conteo de ops
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 9515b9b. La fuente real (can_undo/can_redo/dirty por comparacion) ya existia en el kernel; la toolbar la ignoraba y el header contaba ops. Ahora Undo/Redo de escena deshabilitados con causa sin historial, etiquetas por dominio en escena y logica, y dirty como comparacion pura (spec: size=1 con dirty=false al volver al origen). StatusBar conserva conteo: declarado fuera de ruta.
<!-- SECTION:FINAL_SUMMARY:END -->
