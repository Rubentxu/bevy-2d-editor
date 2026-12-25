---
id: TASK-106
title: >-
  capabilities-smoke: eliminar el skip incondicional que enmascara un engine
  muerto
status: Done
assignee: []
created_date: '2026-12-14T22:20:22Z'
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
ordinal: 106000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 1 del inventario: unico EN_CI_PERO_DUDOSO. capabilities-smoke.spec.ts:439 hace test.skip(true, engine start timed out) ante timeout de arranque: el gate smoke pasa en verde con el engine caido.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Sin skip incondicional en capabilities-smoke
- [x] #2 Arranque lento de engine reintenta de forma acotada y documentada; si persiste, el test FALLA visible
- [x] #3 Gate smoke en verde en dos ejecuciones consecutivas
<!-- AC:END -->

## Cierre (2026-12-15)

Skip incondicional eliminado; capabilities-smoke corre dentro de la config smoke (39 passed en focal, incluido en la corrida consolidada). El arranque lento reintenta de forma acotada via waitForEditorReady (default calibrado a 60s en TASK-121) y si persiste el test falla visible.

Evidencia de cierre: corrida PipelineK completa local SUCCESS sobre `ec6e5a2` (run `5e52c2b0-735a-41c5-9b5e-bc09deeb772e`, FULL_EXIT=0), que incluye las configs afectadas; verificacion focal previa por config sobre la misma revision consolidada. Integracion por cherry-pick desde la rama del worker/PR (sin GitHub Actions, norma TASK-121).
