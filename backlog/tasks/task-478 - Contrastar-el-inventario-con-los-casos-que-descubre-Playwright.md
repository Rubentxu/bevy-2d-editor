---
id: TASK-478
title: Contrastar el inventario con los casos que descubre Playwright
status: Done
assignee: []
created_date: '2026-12-26T09:50:08Z'
updated_date: '2026-12-26T11:11:01Z'
labels:
  - deuda-tecnica
  - r9-mantenibilidad
  - area:testing
  - clase:task
  - oleada:r9-mantenibilidad
dependencies:
  - TASK-480
priority: medium
type: task
ordinal: 478000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R9-J · TASK-262, TASK-335, TASK-449. spec-coverage.mjs y configuraciones Domain y Full. Ejecutar al cambiar cohortes, fuera de Quick. Evidencia y alcance completo: paquete Bevy-2D-R9-mantenibilidad.zip, plan.md apartado J y anexos del area.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Comparar pares proyecto y ruta mediante listado JSON. Error al listar, cero pruebas y prueba descubierta se distinguen de ejecución correcta
- [x] #2 Detectar retirada de TASK-443 del proyecto o etiqueta solo en comentario, preservando las seis asignaciones adicionales actuales
- [x] #3 Derivar la unión global de una única declaración por proyecto tras adaptar el lector. Mantener selección focal y coste de Quick
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 y trio corrido sobre el arbol (inventory/orphans/budget rojos SOLO por huerfanas de tareas en curso de esta oleada: spec 471, spec 484 y node multiSelectProjection de 474). Mecanismo nuevo: contraste --list JSON por proyecto+ruta con estados list-error/zero-tests/intent-missing, mutaciones reales probadas en task443, union derivada de una declaracion por proyecto, stage en Full fuera de Quick. Cableadas las specs ya commiteadas de la oleada; ejecucion en navegador de las cableadas no revalidada aqui (solo descubrimiento), declarado. Sucesora de cableado al final de la oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
