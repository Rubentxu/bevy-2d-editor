---
id: TASK-572
title: >-
  Validar tipos en setComponentField del SDK/CLI: rechazar no-numericos y
  aceptar negativos por argv
status: Done
assignee: []
created_date: '2026-12-27T10:25:37Z'
updated_date: '2026-12-27T11:01:03Z'
labels:
  - r15
  - lumi
  - mejora
dependencies: []
priority: high
ordinal: 572000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Iteracion LUMI-1 (TASK-558 H4/H5): set-component-field acepta 'abc' sobre campos numericos y lo persiste; los negativos por CLI fallan en argv (unexpected argument '-3'). La GUI ya valida inline desde TASK-540; el camino agentico no.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 setComponentField con valor no numerico para campo numerico se rechaza tipado sin mutar (mismo criterio que TASK-540)
- [x] #2 Los CLI aceptan negativos legitimos sin confundirlos con flags
- [x] #3 Testigo SDK+CLI de ambos casos, sin cambio parcial
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-27T11:01:03Z

---

Reverificacion de supervision: un primer rerun dio 3/4 por un editor-scene-cli obsoleto (26 dic) en target/debug que cargo test -p editor-application no reconstruye; tras cargo build del bin, 4/4 en verde. El cierre se mantiene.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: task572_field_types verde sobre 779b1f3. setComponentField insertaba cualquier Value sin mirar el schema ('abc' persistia sobre rotation) y la CLI perdia los negativos en argv. Ahora una politica pura unica validate_field_value en editor-model gobierna servicio y procesador con la misma causa, sin mutar en rechazo, y clap acepta negativos en los tres --value JSON. Campos no declarados sin policia; clamp de GUI queda solo en GUI: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
