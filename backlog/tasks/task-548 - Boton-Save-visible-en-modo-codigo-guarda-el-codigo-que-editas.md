---
id: TASK-548
title: Boton Save visible en modo codigo guarda el codigo que editas
status: Done
assignee: []
created_date: '2026-12-26T20:39:36Z'
updated_date: '2026-12-26T21:26:29Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 548000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoria UX (/tmp/ux-audit-2 shot 12): con main.rs dirty, el Save del menubar abre modal de escena y el codigo sigue sin guardar, sin toast. Ctrl+S y Save-and-Leave funcionan; falta rutear la superficie visible o anunciar el atajo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Save con foco en modo codigo guarda el fichero activo (o no se ofrece con causa visible)
- [x] #2 Tras guardar, el dirty del editor y la barra se limpian a la vez
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre f49fac9. El Save visible mandaba todo a la escena salvo asset; en modo codigo abria el modal de escena y el codigo seguia sin guardar. Ahora rutea al guardado del fichero activo reutilizando la ruta de Ctrl+S (TASK-469/510/518), con fallback honesto si no hay fichero. Spec focal por modo segun worker.
<!-- SECTION:FINAL_SUMMARY:END -->
