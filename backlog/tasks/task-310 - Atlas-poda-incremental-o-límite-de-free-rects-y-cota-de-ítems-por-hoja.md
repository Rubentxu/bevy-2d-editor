---
id: TASK-310
title: 'Atlas: poda incremental o límite de free-rects y cota de ítems por hoja'
status: Done
assignee: []
created_date: '2026-12-24T15:48:03Z'
updated_date: '2026-12-25T09:19:39Z'
labels:
  - audit-2026-12
  - performance
  - area:rust
  - clase:task
  - oleada:audit-2026-12
  - sin-hito
dependencies: []
references:
  - docs/audit-2026-12-security-perf.md
priority: low
type: task
ordinal: 310000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Bajo: en el atlas, la poda de MaxRects es O(F²) por placement y ContactPoint suma O(P) por candidato (crates/editor-model/src/atlas.rs:1188,:1415); BitmapOccupancy escanea la rejilla por ítem (cap 64M celdas por hoja). Poda incremental o límite de free-rects retenidos, y cota de ítems por hoja declarada.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El coste de placement ya no crece cuadrático con los free-rects retenidos (límite o poda incremental)
- [x] #2 atlas_derivatives y atlas focales en verde
<!-- AC:END -->
