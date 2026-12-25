---
id: TASK-383
title: Cablear en pipelines los specs y configs de la mision UX huerfanos
status: Done
assignee: []
created_date: '2026-12-24T22:49:54Z'
updated_date: '2026-12-25T09:19:53Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 383000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
inventory.mjs y orphans.mjs salen en rojo: 18 specs de la mision UX (task341-dock-badges-output, task343-problems-validation-link, task345-workbench-ops-guard, task347-studio-menu-modes, task350-disabled-reasons, task358-first-visible, task362-play-preview-banner, task363-undo-selection, task364-focus-order, task365-cheatsheet, task366-readable-labels, task367-console-filter, task369-playground-replay, task373-gallery, task379-problems-template, task380-compact-tools-dock, task382-sprite-diagnostic-prune, rig-instances) no se ejecuta ninguno en pipeline, y varios configs playwright.taskNNN.* no estan referenciados (CONFIG-NOT-IN-PIPELINE). Hay que cablearlos siguiendo el patron de TASK-275 (linea propia en pipelines/ci/full.pipeline.kts para configs de puerto dedicado, como task269) y/o el de TASK-297 (cohortes por tag domain/full), segun el tag y puerto de cada spec, y refrescar budget-baseline.json SOLO en conteos (method: counts refresh only, sin re-medir legs) con su nota appendada al estilo existente.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 inventory.mjs y orphans.mjs salen con exit 0 y 0 huerfanos
- [x] #2 budget-baseline.json refrescado solo en conteos con nota de metodo; inventory.test.mjs en verde
<!-- AC:END -->
