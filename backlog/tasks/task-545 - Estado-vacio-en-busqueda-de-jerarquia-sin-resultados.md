---
id: TASK-545
title: Estado vacio en busqueda de jerarquia sin resultados
status: Done
assignee: []
created_date: '2026-12-26T20:39:10Z'
updated_date: '2026-12-26T22:09:35Z'
labels:
  - ux
  - gui
dependencies: []
priority: low
ordinal: 545000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoria UX (/tmp/ux-audit-1 shot 13): buscar sin coincidencias deja el panel en blanco sin mensaje mientras el statusbar sigue contando entidades.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Sin resultados se lee 'Ninguna entidad coincide con <texto>' con accion para limpiar
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 6276da9. Buscar sin coincidencias dejaba el panel en blanco; ahora se lee 'Ninguna entidad coincide con <texto>' con accion de limpiar, distinto del vacio real (CTA de TASK-543 intacto). Spec focal por estado segun worker.
<!-- SECTION:FINAL_SUMMARY:END -->
