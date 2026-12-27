---
id: TASK-563
title: >-
  Detectar capacidades sin evidencia y seleccionar la siguiente prueba por
  impacto
status: Done
assignee: []
created_date: '2026-12-27T08:58:27Z'
updated_date: '2026-12-27T09:12:19Z'
labels:
  - r15
  - lumi
dependencies: []
priority: medium
ordinal: 563000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[LUMI-09|] Propuesta R15 LUMI (paquete Bevy-2D-R15-LUMI-backlog.zip, /tmp/r15/tarjetas.md#LUMI-09; objetivo en /tmp/r15/objetivo.md, encaje en /tmp/r15/encaje.md). Antecedentes TASK-171, TASK-187, TASK-238, TASK-271, TASK-399, TASK-404, TASK-519, TASK-554 · GAME-01, GAME-02, GAME-07, GAME-22, GAME-24 Mantener la cobertura actualizada sin añadir otro catálogo mantenido a mano. Inventario de PipelineK y proyección del catálogo. Serializar altas de specs. - [ ] Derivar celdas y restricciones del inventario y pasaportes. Asociar solo pruebas con efecto observado. Mostrar sin evidencia, no aplicable y falta de exposición por separado. - [ ] Una nueva capacidad y una prueba retirada cambian la selección. Detectar referencias rotas y pruebas huérfanas. Las tareas de escenario integran sus propias specs. - [ ] Comparar selector frío y caliente y coste por rol. Mantener gates y receipts vigentes, sin agentes remotos ni vídeo obligatorio en Quick. Tests focales del inventario y revisión de una muestra contra trazas reales. No aumentar el presupuesto para esc
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Derivar celdas y restricciones del inventario y pasaportes. Asociar solo pruebas con efecto observado. Mostrar sin evidencia, no aplicable y falta de exposición por separado.
- [x] #2 Una nueva capacidad y una prueba retirada cambian la selección. Detectar referencias rotas y pruebas huérfanas. Las tareas de escenario integran sus propias specs.
- [x] #3 Comparar selector frío y caliente y coste por rol. Mantener gates y receipts vigentes, sin agentes remotos ni vídeo obligatorio en Quick.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: capability-coverage.mjs corre (114 capacidades desde capabilities.json) sobre dfd0717. Matriz regenerada sin discrepancias contra el TSV del paquete; veredictos: 64 con testigo, 30 declarado-sin-testigo (ejercido indirectamente), 20 sin-evidencia (kinds frontend-workspace). Siguiente prueba seleccionada por impacto: testigo MCP nominal de logic.apply_command. Ninguna capacidad declarada verificada por esta tarea.
<!-- SECTION:FINAL_SUMMARY:END -->
