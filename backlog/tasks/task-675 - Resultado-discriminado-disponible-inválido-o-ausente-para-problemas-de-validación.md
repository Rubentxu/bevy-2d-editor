---
id: TASK-675
title: >-
  Resultado discriminado disponible, inválido o ausente para problemas de
  validación
status: To Do
assignee: []
created_date: '2026-12-28T12:40:20Z'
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
- [ ] #1 Resultado discriminado disponible, inválido o ausente con decodificación compartida y una sola consulta inicial.
- [ ] #2 Se conserva la última observación en fallo indicando antigüedad, las alertas solo se retiran tras una lista vacía válida y getValidationIssues migra al agregador vigente.
<!-- AC:END -->
