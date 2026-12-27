---
id: TASK-572
title: >-
  Validar tipos en setComponentField del SDK/CLI: rechazar no-numericos y
  aceptar negativos por argv
status: In Progress
assignee: []
created_date: '2026-12-27T10:25:37Z'
updated_date: '2026-12-27T10:39:18Z'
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
- [ ] #1 setComponentField con valor no numerico para campo numerico se rechaza tipado sin mutar (mismo criterio que TASK-540)
- [ ] #2 Los CLI aceptan negativos legitimos sin confundirlos con flags
- [ ] #3 Testigo SDK+CLI de ambos casos, sin cambio parcial
<!-- AC:END -->
