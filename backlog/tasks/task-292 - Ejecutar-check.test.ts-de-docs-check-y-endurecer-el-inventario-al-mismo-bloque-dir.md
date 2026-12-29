---
id: TASK-292
title: >-
  Ejecutar check.test.ts de docs-check y endurecer el inventario al mismo bloque
  dir
status: Done
assignee: []
created_date: '2026-12-24T15:45:37Z'
updated_date: '2026-12-25T09:19:37Z'
labels:
  - audit-2026-12
  - testing
  - area:testing
  - clase:enhancement
  - oleada:audit-2026-12
  - sin-hito
dependencies: []
references:
  - docs/audit-2026-12-testing.md
priority: medium
type: enhancement
ordinal: 292000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo MEDIA H3: tools/docs-check/check.test.ts nunca se ejecuta (el stage solo corre `npm run check`, full:12-17), pero el inventario lo declara cubierto porque matchea directorio + cualquier `npm test` global del pipeline (inventory.mjs:76-80); los 4 `npm test` reales son de los archcheck (full:45,53,61,69). Añadir `npm test` al stage docs-check (1 línea) y endurecer el check del inventario a directorio + `npm test` en el mismo bloque dir(...).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El stage docs-check ejecuta npm test además de npm run check
- [x] #2 inventory.mjs solo declara cubierto un paquete tools si su propio bloque ejecuta npm test
<!-- AC:END -->
