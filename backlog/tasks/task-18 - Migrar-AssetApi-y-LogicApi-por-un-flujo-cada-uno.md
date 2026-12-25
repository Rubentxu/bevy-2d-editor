---
id: TASK-18
title: Migrar AssetApi y LogicApi por un flujo cada uno
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:54Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-3
dependencies:
  - TASK-17
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H3.04
type: task
ordinal: 18000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Servicios de assets/grafos consumen interfaces inyectables por capacidad.

## Evidencia real requerida
Playwright asset save/reopen y logic create/open/edit/undo; typecheck.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- frontend/src/services/scene-assets.ts#scene-assets

Clave de migración: H3.04 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Assets CRUD y logic open/edit usan el backend tipado sin recurrir a globals. *(Verificado: `AssetApi` list->open->save y `LogicApi` list->open->getActive como factories inyectables en `frontend/src/services/asset-api.ts`/`logic-api.ts`; las exportaciones legacy delegan sin rewiring de componentes.)*
- [x] #2 Errores de recurso ausente y JSON inválido se traducen a fallos tipados legibles. *(Verificado: sin tocar Rust, la capa TS clasifica los strings reales de Rust — `Asset not found`->AssetNotFoundError/NOT_FOUND, `No asset open`->NOT_OPEN, parse/JSON malformado->INVALID_JSON, analogo en logic; falsacion por mutacion del guard de parse.)*
- [x] #3 Un test fake y uno con WASM real prueban cada capacidad. *(Verificado: fake Node 22 passed; WASM real 4 passed — asset save/reopen con version incrementada y logic create/open/edit/undo, missing-id con nombre/code/assetId/instanceof contra el string Rust real. Hermana `logic-graph-persistence` 4/4; `project-asset-browser` con fallo preexistente confirmado sobre la base, no regresion.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-18)**: un flujo por capacidad con el patron SceneApi (TASK-16/17) — modulos nuevos `asset-api.ts`/`logic-api.ts` sin imports de runtime, factories inyectables y fachadas legacy que delegan conservando firmas. Sin cambio Rust ni de componentes.
- **Errores**: Rust lanza strings sin tipo; TS clasifica por prefijo real verificado en `lib.rs`. Cambio declarado: `getActiveLogicGraph` ya no traga todo a null (solo null sin grafo abierto; JSON invalido lanza tipado).
- **Residuales inventariados**: en scene-assets quedan por camino directo create/rename/duplicate/delete/close, catalog/document JSON getters, log state (parse sin guard), dispatch/undo/redo, instances/overrides/layers/previews, export y fetchAssetForInstance; en logic-graphs, bind/unbind/set-field-override con Error plano.
- **Cableado CI (supervisor)**: specs (@domain) al paso domain y typecheck explicito de helpers/specs nuevos.
- **Merge**: PR #218 squash `bf832d6` en `origin/main`; CI 12/12 pass.
