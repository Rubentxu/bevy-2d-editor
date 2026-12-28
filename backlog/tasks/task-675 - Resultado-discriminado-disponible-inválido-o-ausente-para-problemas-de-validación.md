---
id: TASK-675
title: >-
  Resultado discriminado disponible, inválido o ausente para problemas de
  validación
status: Done
assignee: []
created_date: '2026-12-28T12:40:20Z'
updated_date: '2026-12-28T13:07:19Z'
labels:
  - frontend-validacion
  - r25
  - r25-05
dependencies: []
priority: medium
ordinal: 675000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-05 · frontend/src/hooks/useProblems.ts:30,202 y services/validation-center.ts:337: un payload corrupto y una lista vacía se representan igual. Resultado discriminado disponible, inválido o ausente.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Resultado discriminado disponible, inválido o ausente con decodificación compartida y una sola consulta inicial.
- [x] #2 Se conserva la última observación en fallo indicando antigüedad, las alertas solo se retiran tras una lista vacía válida y getValidationIssues migra al agregador vigente.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
decodeDiagnosticList/fetchSpriteIssues compartidos en validation-center; resultado available/invalid/absent (corrupto != vacío); transiciones puras conservan última observación con antigüedad (stale/lastObservedAt) y solo la lista available retira alertas; useProblems migra a getAllValidationIssuesResult con una sola consulta inicial. Evidencia: --profile all exit 0 reverificado (validation-center 29 aserciones, useProblems 20). NOT_RUN: E2E/Playwright; los proofs nuevos quedan en --profile all sin pin en quick (fuera de propiedad) y ComponentCard.tsx conserva su copia de parseDiagnosticList como candidata fuera de alcance. Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
