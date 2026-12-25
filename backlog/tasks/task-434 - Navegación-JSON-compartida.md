---
id: TASK-434
title: Navegación JSON compartida
status: Done
assignee: []
created_date: '2026-12-25T21:08:02Z'
updated_date: '2026-12-25T21:39:27Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:history
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: medium
type: task
ordinal: 434000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Extraer solo navegación técnica repetida, no semántica de comandos.
Reserva: history
Referencias: crates/editor-model/src/{asset_operation_log,logic_operation_log}.rs
Antecedentes: ADR-0007
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Preservar ADR-0007 y errores de dominio
- [x] #2 No crear campos ausentes y devolver valor anterior sin copia innecesaria
- [x] #3 Pruebas de rutas vacías, inexistentes, no objeto e inversas
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: asset_operation_log 35/35 y logic_operation_log 39/39 sobre 1f1ee95. Unica copia literal de set_field_path_vec extraida a json_field_path.rs (navegacion tecnica); errores de dominio y ADR-0007 quedan en cada log; sin crear campos ausentes en lectura; inversas intactas por las suites de ambos dominios.
<!-- SECTION:FINAL_SUMMARY:END -->
