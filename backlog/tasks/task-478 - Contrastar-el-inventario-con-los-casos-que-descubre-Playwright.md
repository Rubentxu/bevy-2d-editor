---
id: TASK-478
title: Contrastar el inventario con los casos que descubre Playwright
status: In Progress
assignee: []
created_date: '2026-12-26T09:50:08Z'
updated_date: '2026-12-26T11:02:56Z'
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
- [ ] #1 Comparar pares proyecto y ruta mediante listado JSON. Error al listar, cero pruebas y prueba descubierta se distinguen de ejecución correcta
- [ ] #2 Detectar retirada de TASK-443 del proyecto o etiqueta solo en comentario, preservando las seis asignaciones adicionales actuales
- [ ] #3 Derivar la unión global de una única declaración por proyecto tras adaptar el lector. Mantener selección focal y coste de Quick
<!-- AC:END -->
