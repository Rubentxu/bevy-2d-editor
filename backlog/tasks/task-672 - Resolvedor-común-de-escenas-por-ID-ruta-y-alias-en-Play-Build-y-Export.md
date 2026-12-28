---
id: TASK-672
title: Resolvedor común de escenas por ID, ruta y alias en Play, Build y Export
status: Done
assignee: []
created_date: '2026-12-28T12:39:50Z'
updated_date: '2026-12-28T12:52:59Z'
labels:
  - frontend-resolucion
  - r25
  - r25-02
dependencies: []
priority: high
ordinal: 672000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-02 · frontend/src/services/build-export-handoff.ts:327 y play-window-handoff.ts:196 mezclan ID, ruta, nombre y fichero en una búsqueda; Build depende del orden de entrada (connascence de orden y significado). Un resolvedor común del proyecto.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Resolvedor común del proyecto con orden documentado ID exacto, ruta exacta y alias único, rechazando colisiones entre candidatos de la misma categoría.
- [x] #2 Verificar A/B y B/A en Play, Build y Export con paridad frente al resolvedor de Rust; la selección manual válida se mantiene.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
scene-resolver.ts común: ID exacto > ruta exacta > alias único; colisión en la categoría decididora devuelve ambiguous sin fallthrough ni orden de entrada; espeja build_game_plan/path_for_id de Rust en ID/ruta (alias es compat frontend documentada). Play/Build/Export lo consumen con diagnósticos explícitos y selección manual intacta. Evidencia: --profile quick exit 0 reverificado (build-export 92 aserciones, play-window 39), tsc/eslint del worker verdes. Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
