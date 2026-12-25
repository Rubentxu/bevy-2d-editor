---
id: TASK-110
title: Cablear a CI las configs huerfanas a11y, persistence y performance
status: Done
assignee: []
created_date: '2026-12-14T22:20:39Z'
updated_date: '2026-12-25T09:19:15Z'
labels:
  - ux
  - gui
  - tests
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-99
priority: high
type: task
ordinal: 110000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Secciones 1 y 4: playwright.a11y.config.ts, playwright.persistence.config.ts y playwright.performance.config.ts no estan referenciadas en ci.yml. Superficies SIN_CUBRIR en CI: a11y con axe, persistencia OPFS/crash, rendimiento (1k entidades, catalogo, grafo).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 a11y con axe corre en CI por PR con cero violaciones criticas o deuda confesada y acotada
- [x] #2 persistence (OPFS/crash/corrupcion) corre en CI como paso separado
- [x] #3 performance corre como job diario no bloqueante con umbrales registrados
- [x] #4 Ninguna de las tres configs queda sin referenciar ni se borra sin justificacion
<!-- AC:END -->

## Cierre (2026-12-15)

a11y y persistence cableadas como steps separados y bloqueantes en `pipelines/ci/full.pipeline.kts` (commit `c6b7f17`); performance queda en `pipelines/maintenance/performance.pipeline.kts` no bloqueante con umbrales en los specs. Deuda a11y confesada y acotada (2 nodos .kbd-hint, color-contrast 4.08:1, regla activa, filtro solo esos nodos). Bug de puentes de fuentes derivado a TASK-122.

Evidencia de cierre: corrida PipelineK completa local SUCCESS sobre `ec6e5a2` (run `5e52c2b0-735a-41c5-9b5e-bc09deeb772e`, FULL_EXIT=0), que incluye las configs afectadas; verificacion focal previa por config sobre la misma revision consolidada. Integracion por cherry-pick desde la rama del worker/PR (sin GitHub Actions, norma TASK-121).
