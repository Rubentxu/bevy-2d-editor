---
id: TASK-592
title: Cablear specs R16 en el inventario PipelineK y refrescar baseline
status: Done
assignee: []
created_date: '2026-12-27T16:24:41Z'
updated_date: '2026-12-27T21:07:44Z'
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
- [x] #4 Pin capabilities (77 vs 76) resuelto con evidencia: binario fresco y re-pin solo si el conteo real cambió
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-27T21:07:44Z

---

Reconciliación TASK-608 (2026-12-27): casillas marcadas = rerun de cierre declarado + commit ancestro + artefacto en HEAD; re-verificación en la revisión actual NOT_RUN. AC1-AC3 sin marcar: probados en 1b8577e sobre HEAD limpio; no aseverables en la revisión actual sin rerun limpio del trío (recibos PipelineK stale desde 2026-12-25). AC4 marcado como hecho histórico.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Trío verde (verificado supervisor: inventory/orphans budget PASS exit 0 sin args; --check no es flag de esos dos scripts). Baseline: specs 278→280, rustTotal 215→219, nodeTotal 14→16, configs 76→79, rustIgnoredUnwired 18→19 (lane GPU TASK-584 declarada, no cableada a gate headless por diseño), provider 16→17; cada subida con causa en el method del baseline. 581/586 como pasos titulares en full.pipeline.kts (validate OK), 589 ya cubierta por proyecto serial, 590 lane manual declarada con evidencia PASS en HEAD. Proofs 581/586 pinneados en quick (16 suites). Pin capabilities 76→77: la 77ª entrada (asset.create_tile_layer, TASK-564) ya estaba en el contrato desde el baseline TASK-574; re-pin con binario fresco verde. Commit 7aebd13. Rojos residuales ajenos: 3 tests --list TASK-478/487/501 por import TASK-522, fuera de esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
