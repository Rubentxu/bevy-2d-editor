---
id: TASK-158
title: Renombrar '+ From Recipe' para que diga lo que hace
status: Done
assignee: []
created_date: '2026-12-16T16:03:07Z'
updated_date: '2026-12-25T09:19:19Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: low
type: task
ordinal: 158000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: F-06/SS5.12 (goldfish CORREGIR bajo): la accion '+ From Recipe' del panel de jerarquia es ambigua sobre su resultado. Renombrar a texto que describa el resultado (p. ej. 'Add entity from recipe...') y ajustar specs que lo busquen por nombre visible.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 La accion se entiende sin probarla (texto orientado a resultado)
- [ ] #2 Specs de jerarquia en verde
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrado d2fda75: rotulo '+ From Recipe' -> '+ Logic from recipe' (HierarchyPanel). Desviacion medida: la redaccion larga del informe rompia el limite de densidad TASK-88 (3 filas/92px); la elegida conserva layout (header 60px, 2 filas). Captura /tmp/ux-fix-158/hierarchy-panel.png verificada; grep del rotulo viejo = 0 en src/tests; tsc limpio. Specs hierarchy-logic-actions y task88-panel-density actualizadas; reejecucion en el chequeo final de integracion.
<!-- SECTION:NOTES:END -->
