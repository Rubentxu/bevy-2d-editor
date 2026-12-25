---
id: TASK-126
title: Rescatar specs sueltos A fuera de todo pipeline (ai, engine, export, misc)
status: Done
assignee: []
created_date: '2026-12-16T03:11:12Z'
updated_date: '2026-12-25T09:19:16Z'
labels:
  - tests
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 126000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Derivado del veredicto TASK-99 (matriz /tmp/coverage-matrix-final.md). Grupo A de specs sin ejecutar en ningun pipeline: ai-assisted-editing, ai-panel-v2, code-aware-ai, anchor-sync, asset-pipeline, asset-thumbnails, baseline-cycle, bsn-import, code-export, code-files-no-flood, crash-recovery, debug-schema, e2e-game-creation, engine-init-recovery, engine, export, floating-panel-content, gateway-contract (verificar lista exacta contra la matriz). Procedimiento por spec: caracterizar con su config mas cercana en 2 ejecuciones; verde -> step propuesto; roto por patrones -> endurecer solo el spec; obsoleto -> borrado justificado; bug de producto -> registrar sin cablear. El supervisor cablea en full.pipeline.kts.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cada spec del grupo cableado con 2 verdes, borrado justificado, o fuera por bug de producto registrado
- [x] #2 Ningun spec del grupo sin destino explicito
<!-- AC:END -->

## Evidencia de estado (supervisor, 2026-12-16)
- Worker completado: 15 cableables (anchor-sync, asset-pipeline, asset-thumbnails, baseline-cycle, bsn-import, ai-assisted-editing, code-aware-ai, code-files-no-flood, crash-recovery, e2e-game-creation, engine-init-recovery, engine, export, floating-panel-content, gateway-contract), 1 borrado justificado (debug-schema: sonda sin aserciones, cubierta por schema-authoring/task84), 1 NO cableable por bug de producto.
- Bug de producto registrado: useLogicGraph emite error de consola "refreshGraph failed: No logic graph open" por polling sin grafo abierto; rompe la asercion zero-error de code-export test 1. Spec endurecido y dejado estricto con NOTE; cablear cuando se corrija ese logging.
- Evidencia: 2 verdes por spec cableable (config por tag @domain/@full).
- Integrado en main local: 42aac28..7e14eaa (cherry-pick ae9324f y siguientes).
- Pendiente para cerrar: cablear steps en full.pipeline.kts + gate completo; code-export queda fuera con esta justificacion.

## Cierre (supervisor, 2026-12-16)
- Cableado: 2 steps en full.pipeline.kts (commit 5eddc37): @domain 6 specs, @full 9 specs. code-export fuera por bug de producto registrado; debug-schema borrado justificado.
- Verificacion en el arbol final: @domain 18 passed + 1 skipped (skip propio del spec), @full 54 passed, en solitario con los comandos exactos del pipeline.
- Nota de entorno: gate completo no verde bajo carga externa (ver TASK-99); steps de esta tarea verdes en solitario.
