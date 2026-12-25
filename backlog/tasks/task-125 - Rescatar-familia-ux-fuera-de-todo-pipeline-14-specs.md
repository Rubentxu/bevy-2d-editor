---
id: TASK-125
title: Rescatar familia ux-* fuera de todo pipeline (14 specs)
status: Done
assignee: []
created_date: '2026-12-16T03:10:58Z'
updated_date: '2026-12-25T09:19:16Z'
labels:
  - ux
  - gui
  - tests
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 125000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Derivado del veredicto TASK-99: la matriz regenerada desde pipelines/ci/full.pipeline.kts (via --list) muestra 67 specs fuera del pipeline bloqueante; 7 son perf-* cubiertas por pipelines/maintenance/performance.pipeline.kts. Quedan ~60 sin ejecutar en ningun pipeline. Esta tarea cubre la familia ux-*: ux-cheatsheet, ux-commands, ux-dock, ux-drag-dock, ux-floating-panel, ux-menubar, ux-multi-select, ux-onboarding, ux-search, ux-toasts, ux-toolbar, ux-welcome, ux-workspaces, ux-tier2-panel-polish (verificar contra /tmp/coverage-matrix-final.md). Procedimiento por spec: caracterizar con su config mas cercana (playwright.full.config.ts probablemente) en 2 ejecuciones; si verde, proponer step; si roto por patrones (a)-(d), endurecer solo el spec; si obsoleto sin valor, borrado justificado; si destapa bug de producto, registrar y no cablear. El supervisor cablea los steps en full.pipeline.kts.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cada spec de la familia esta cableado en el pipeline bloqueante con 2 ejecuciones verdes, o borrado con justificacion en esta tarea, o fuera por bug de producto registrado con evidencia
- [x] #2 Ningun spec de la familia queda sin destino explicito
<!-- AC:END -->

## Evidencia de estado (supervisor, 2026-12-16)
- Worker completado: 14/14 cableables (10 intactos, 4 endurecidos: schema dock-prefs 3->4 en ux-drag-dock y ux-floating-panel; schema 1->4 + esperas poll en ux-tier2-panel-polish; selector de menu portalizado en ux-workspaces). 0 borrados, 0 bugs de producto.
- Evidencia: 2 verdes por spec con playwright.full.config.ts, un archivo por invocacion, en solitario.
- Integrado en main local: 8a4dabb, 1c499d5, f145962, 1e047e5 (diff contra worktree del worker = 0).
- Pendiente para cerrar: cablear step conjunto en pipelines/ci/full.pipeline.kts + gate completo PipelineK en verde.

## Cierre (supervisor, 2026-12-16)
- Cableado: step conjunto en pipelines/ci/full.pipeline.kts (commit 5eddc37).
- Verificacion en el arbol final (incl. fix TASK-128): step ux-* en solitario 68 passed. Mas 2 verdes por spec del worker.
- Nota de entorno: el gate completo PipelineK no pudo completarse verde bajo la carga externa del host (fallos en steps preexistentes ajenos a esta tarea; ver TASK-99). Los steps de esta tarea pasan con el comando exacto del pipeline en solitario.
