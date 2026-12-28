---
id: TASK-661
title: Aislar la preparación de planes de Code Mode
status: To Do
assignee: []
created_date: '2026-12-28T09:37:50Z'
labels:
  - adaptadores
  - r24
  - r24-09c
dependencies: []
priority: medium
ordinal: 661000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-09c · El análisis de planes comparte binario con transporte, plazos y creación de procesos.
Extraer parse_data_plan y las reglas de referencias a un módulo Rust puro. Mantener ejecución y política de permisos en su propietario actual.
Antecedentes TASK-625
Base 1245cc5 · crates/editor-application/src/bin/editor-code-mode.rs:474
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Validar un plan de dos pasos y resolver la referencia al primero sin levantar el servidor.
- [ ] #2 Una referencia adelantada se diagnostica antes de invocar el transporte.
<!-- AC:END -->
