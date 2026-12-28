---
id: TASK-642
title: Cablear task595 y task619 en pipelines y fijar la baseline R22
status: Done
assignee: []
created_date: '2026-12-28T00:50:05Z'
updated_date: '2026-12-28T01:00:25Z'
labels: []
dependencies: []
priority: high
ordinal: 642000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora de inventario de la oleada R22 (patrón 449/468/489/503/519/554/574/592). Cablear en las pipelines de PipelineK los specs huérfanos task595-logic-degraded-recovery.spec.ts (TASK-595) y task619-ux-loop.spec.ts (TASK-619), actualizar los conteos desfasados del agent-journey (discover-mcp espera 75 y el inventario ya declara 130; diagnose espera 5 tests y hay 8, deriva detectada en TASK-629), reparar el fixture de test-release-candidate-identity si queda alguna deriva con la lista de componentes de TASK-604, y refrescar la baseline de inventario/orphans/budget sobre HEAD limpio con los conteos reales (sin subir límites en falso). Incluir los proofs nuevos de la oleada (webmcp-host-build, runtime-host) si aún no están en node-proofs.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El trío inventory/orphans/budget pasa en verde sobre HEAD limpio con los specs 595/619 cableados y ejecutándose por su lane.
- [ ] #2 Los conteos del journey y de capacidades coinciden con el inventario real (130) o el paso declara su deriva con evidencia.
- [ ] #3 La baseline queda fijada con conteos reales reproducibles; ningún límite se sube sin medición que lo justifique.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Trío verde con baseline R22 fijada sobre conteos reales medidos (verificado supervisor: inventory/orphans/budget exit 0, specs 282/282, huérfanos 0). Cableados titulares task595 (puerto 53595) y task619 (53619) en full.pipeline.kts y ejecutados de verdad por su lane (1 passed cada uno; L2 ticks NOT_RUN por diseño GUI). Conteos del journey corregidos en vivo: capabilities/discover 75→130 (MCP limit=100 devuelve 100), diagnose 5→8 (corrida real 8 passed). Baseline: rustTotal 219→237 (+18 targets commiteados), nodeTotal 16→18 (proofs 628/641 ya pinneados), galleryTotal 4→5, configs 79→81 (las 2 focales ahora referenciadas); único cap subido con justificación: rustIgnoredUnwired 19→20 por la lane deliberada task640_real_listening (sonda de dispositivo real). Fixture de identidad verificado verde tal cual (49/49) contra la lista TASK-604, sin cambios. Commit 9d668e4. NOT_RUN: baterías completas quick/full de PipelineK (validate --compile-only verde + ejecuciones focales), journey completo y paso CodeMode (sin proveedor OpenSandbox), provider tests ejecutados (0/16 NOT_RUN, informativo por diseño). Nota de entorno: TMPDIR en tmpfs casi lleno causó un ENOSPC transitorio; el lock packed-refs obsoleto de otra sesión quedó intacto.
<!-- SECTION:FINAL_SUMMARY:END -->
