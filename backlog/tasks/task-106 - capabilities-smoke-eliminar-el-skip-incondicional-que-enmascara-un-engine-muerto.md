---
id: TASK-106
title: >-
  capabilities-smoke: eliminar el skip incondicional que enmascara un engine
  muerto
status: In Progress
assignee: []
created_date: '2026-12-14T22:20:22Z'
labels:
  - ux
  - gui
  - tests
dependencies:
  - TASK-99
priority: high
ordinal: 106000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 1 del inventario: unico EN_CI_PERO_DUDOSO. capabilities-smoke.spec.ts:439 hace test.skip(true, engine start timed out) ante timeout de arranque: el gate smoke pasa en verde con el engine caido.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Sin skip incondicional en capabilities-smoke
- [ ] #2 Arranque lento de engine reintenta de forma acotada y documentada; si persiste, el test FALLA visible
- [ ] #3 Gate smoke en verde en dos ejecuciones consecutivas
<!-- AC:END -->
