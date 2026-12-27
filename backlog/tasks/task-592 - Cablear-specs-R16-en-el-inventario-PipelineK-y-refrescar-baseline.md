---
id: TASK-592
title: Cablear specs R16 en el inventario PipelineK y refrescar baseline
status: In Progress
assignee: []
created_date: '2026-12-27T16:24:41Z'
updated_date: '2026-12-27T16:24:55Z'
labels: []
dependencies: []
priority: high
ordinal: 592000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora de inventario de la oleada R16 (patrón TASK-449/468/489/503/519/554/574). Al cierre de TASK-575..590+591 el trío tools/pipeline-inventory/{inventory,orphans,budget}.mjs quedó rojo por drift declarado: huérfanos de TASK-581 (task581-play-window.spec.ts, play-window-handoff.test.ts), proof de TASK-586 sin pinnear en --profile quick, spec TASK-589 (playwright.task589.config.ts) y validador TASK-590 (scripts/validar-campana-590.mjs + resultados) sin cablear, rustIgnoredUnwired 19>18, y pin capabilities 77 vs 76 en scene_cli (TASK-587 lo atribuyó a binario stale del target compartido: con binario fresco served==contract; verificar antes de re-pinnear). Cablear cada spec nueva en su sitio correcto del inventario, regenerar baseline solo con conteos reales, y NO subir límites para ocultar fallos: si un conteo sube, que sea porque la cobertura real subió y quede dicho.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Trío inventory/orphans/budget exit 0 sobre HEAD limpio
- [ ] #2 Specs R16 (581/586/589/590) descubiertas por el inventario sin huérfanos y con casos no nulos donde aplica
- [ ] #3 node-proofs --profile quick exit 0 incluyendo proofs 586/589 pinneados
- [ ] #4 Pin capabilities (77 vs 76) resuelto con evidencia: binario fresco y re-pin solo si el conteo real cambió
<!-- AC:END -->
