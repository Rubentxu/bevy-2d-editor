---
id: TASK-661
title: Aislar la preparación de planes de Code Mode
status: Done
assignee: []
created_date: '2026-12-28T09:37:50Z'
updated_date: '2026-12-28T11:26:26Z'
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
- [x] #1 Validar un plan de dos pasos y resolver la referencia al primero sin levantar el servidor.
- [x] #2 Una referencia adelantada se diagnostica antes de invocar el transporte.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
parse_data_plan y resolución de referencias extraídos a code_mode_plan.rs puro (#[path] sin bin extra); ejecución/permisos/transporte quedan en el binario y el parse precede al spawn. Evidencia: cargo test -p editor-application --bin editor-code-mode -> 10 passed (supervisor reverificado). Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
