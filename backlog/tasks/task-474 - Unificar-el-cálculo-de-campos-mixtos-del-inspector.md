---
id: TASK-474
title: Unificar el cálculo de campos mixtos del inspector
status: Done
assignee: []
created_date: '2026-12-26T09:49:37Z'
updated_date: '2026-12-26T10:32:39Z'
labels:
  - deuda-tecnica
  - r9-mantenibilidad
  - area:frontend
  - clase:task
  - oleada:r9-mantenibilidad
dependencies: []
priority: medium
type: task
ordinal: 474000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R9-F · TASK-31, TASK-247. useMultiSelectSummary, InspectorPanel y handleSetFieldOnMultiple. Vincular con E-010 sin dar por reproducido su gesto. Evidencia y alcance completo: paquete Bevy-2D-R9-mantenibilidad.zip, plan.md apartado F y anexos del area.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 AB y BA producen los mismos campos y cantidades. Una clave ausente se diferencia de null y se muestra como no editable en grupo salvo política explícita
- [x] #2 Resumen y filas se derivan de una proyección única, sin búsqueda lineal por cada seleccionado. Medir con 1, 100 y 1000 seleccionados
- [x] #3 Editar un solo eje conserva el resto de valores y un único Undo restaura cada valor original. Verificar orden y destinos
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre c7b3592 (worker: proof 42 aserciones, Playwright focal 2 passed con un unico dispatch y Undo unico, regresiones 13 verdes). Defecto medido con replica: AB omitia y que BA marcaba mixto, ausente confundido con null segun orden, cabecera contaba tipos como entidades. Proyeccion unica en orden de documento; ausente=unavailable no editable. Ejemplo de destinos acordado para TASK-475 en el docstring de multiSelectProjection.ts. Su spec focal queda sin cablear a domain (sucesora de inventario, patron TASK-468). E-010 solo vinculado, gesto no reproducido.
<!-- SECTION:FINAL_SUMMARY:END -->
