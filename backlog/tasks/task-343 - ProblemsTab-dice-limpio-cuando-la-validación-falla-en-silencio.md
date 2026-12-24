---
id: TASK-343
title: ProblemsTab dice limpio cuando la validación falla en silencio
status: In Progress
assignee: []
created_date: '2026-12-24T19:30:59Z'
updated_date: '2026-12-24T19:59:54Z'
labels:
  - ux
dependencies: []
priority: high
ordinal: 343000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El error de validación va solo a console.warn (frontend/src/components/ProblemsTab.tsx:136) y el panel renderiza No problems found, estado falso de salud. ValidationCenter sí muestra el error (ValidationCenter.tsx:525) y ambos componen getAllValidationIssues sin enlace entre sí. Hay que mostrar el error en Problems con reintento, y enlazar el problema concreto con su detalle en Validation Center en vez de duplicar códigos crudos.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Si la validación falla, ProblemsTab muestra el fallo y una acción de reintento; nunca el mensaje de limpio
- [ ] #2 Cada problema enlaza a su detalle en Validation Center
<!-- AC:END -->
