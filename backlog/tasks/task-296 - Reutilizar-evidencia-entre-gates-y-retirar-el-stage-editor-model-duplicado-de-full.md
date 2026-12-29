---
id: TASK-296
title: >-
  Reutilizar evidencia entre gates y retirar el stage editor-model duplicado de
  full
status: Done
assignee: []
created_date: '2026-12-24T15:46:10Z'
updated_date: '2026-12-25T09:19:33Z'
labels:
  - audit-2026-12
  - testing
  - area:testing
  - clase:task
  - oleada:audit-2026-12
  - sin-hito
dependencies: []
references:
  - docs/audit-2026-12-testing.md
priority: low
type: task
ordinal: 296000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo BAJA H7: duplicación de ejecución cross-gate sin reutilización — orphans+inventory corren en quick y contracts (full solo orphans), budget solo en contracts, editor-model se testea DOS veces en full (full.pipeline.kts:38 stage propio + :101 workspace), y archcheck/wasm/static se repiten contracts↔full sin compartir receipt. Aceptar el receipt del quick en contracts para la misma revisión y retirar el stage editor-model-purity duplicado de full (el workspace ya lo incluye), conservando sus builds de pureza.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 contracts reutiliza la evidencia del quick para la misma revisión en vez de repetir inventory/orphans
- [x] #2 full ya no ejecuta dos veces los tests de editor-model (un solo pase), sin perder los builds de pureza
<!-- AC:END -->
