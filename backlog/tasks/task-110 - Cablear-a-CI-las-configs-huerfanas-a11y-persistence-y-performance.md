---
id: TASK-110
title: Cablear a CI las configs huerfanas a11y, persistence y performance
status: In Progress
assignee: []
created_date: '2026-12-14T22:20:39Z'
labels:
  - ux
  - gui
  - tests
dependencies:
  - TASK-99
priority: high
ordinal: 110000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Secciones 1 y 4: playwright.a11y.config.ts, playwright.persistence.config.ts y playwright.performance.config.ts no estan referenciadas en ci.yml. Superficies SIN_CUBRIR en CI: a11y con axe, persistencia OPFS/crash, rendimiento (1k entidades, catalogo, grafo).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 a11y con axe corre en CI por PR con cero violaciones criticas o deuda confesada y acotada
- [ ] #2 persistence (OPFS/crash/corrupcion) corre en CI como paso separado
- [ ] #3 performance corre como job diario no bloqueante con umbrales registrados
- [ ] #4 Ninguna de las tres configs queda sin referenciar ni se borra sin justificacion
<!-- AC:END -->
