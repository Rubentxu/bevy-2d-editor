---
id: TASK-292
title: >-
  Ejecutar check.test.ts de docs-check y endurecer el inventario al mismo bloque
  dir
status: In Progress
assignee: []
created_date: '2026-12-24T15:45:37Z'
updated_date: '2026-12-24T16:59:14Z'
labels:
  - audit-2026-12
  - testing
dependencies: []
references:
  - docs/audit-2026-12-testing.md
priority: medium
ordinal: 292000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo MEDIA H3: tools/docs-check/check.test.ts nunca se ejecuta (el stage solo corre `npm run check`, full:12-17), pero el inventario lo declara cubierto porque matchea directorio + cualquier `npm test` global del pipeline (inventory.mjs:76-80); los 4 `npm test` reales son de los archcheck (full:45,53,61,69). Añadir `npm test` al stage docs-check (1 línea) y endurecer el check del inventario a directorio + `npm test` en el mismo bloque dir(...).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El stage docs-check ejecuta npm test además de npm run check
- [ ] #2 inventory.mjs solo declara cubierto un paquete tools si su propio bloque ejecuta npm test
<!-- AC:END -->
