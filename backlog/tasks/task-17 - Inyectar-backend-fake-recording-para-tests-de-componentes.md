---
id: TASK-17
title: Inyectar backend fake/recording para tests de componentes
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
  - TASK-16
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H3.03
type: task
ordinal: 17000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Los tests React no dependen de globals WASM para probar UI sin motor.

## Evidencia real requerida
Unit component test y smoke Playwright del mismo caso de reparent.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- frontend/src/engine-bridge.ts#initEngine

Clave de migración: H3.03 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 SceneApi fake permite probar loading; error; undo y reparent sin abrir browser. *(Verificado: `frontend/tests/helpers/scene-api-fake.ts` + 13 tests Node-only en `frontend/tests/task17-sceneapi-fake.spec.ts` — sobre exacto a padre/raiz, errores ciclo/ID como `result.error` sin mutar, pendiente observable, undo por reproduccion del inverso. Limites declarados: undo vive fuera de SceneApi (`handleUndo`); loading sin flag en el handler actual, se prueba la costura pending->resolved.)*
- [x] #2 El fake implementa el mismo contrato TS que el adapter real y falla si este cambia. *(Verificado: `implements SceneApi` + tipo real `SceneDispatch` + aserciones `Equal`/`Expect` sobre tuplas exactas; falsacion con tercer parametro anadido a `reparent` -> TS2344 en el propio fake. El paso typecheck de CI comprueba los ficheros del fake con flags del tsconfig.)*
- [x] #3 Playwright smoke de bridge real se mantiene como prueba complementaria; no sustituida. *(Verificado: specs reales intactos — `task16-sceneapi-reparent` + `entity-drag-drop` 11 passed contra WASM real; el spec del fake entra ademas en el paso domain de CI.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-17)**: fake recording en el arbol de tests (`frontend/tests/helpers/scene-api-fake.ts`), sin cambio de codigo de producto y sin dependencias nuevas (runner Node de Playwright). Graba intencion, sobre (construido con el `buildReparentEnvelope` real), estado y resultado; outcomes FIFO guionizados (exito/error/deferred); errores resuelven como `result.error` sin lanzar; las llamadas con exito apilan undo.
- **Contrato**: ligado por `implements SceneApi`, el tipo real `SceneDispatch` y `Equal`/`Expect` sobre tuplas exactas — el `implements` a secas no bastaba por bivarianza de metodos. Falsacion ejecutada y revertida (TS2344).
- **Cableado CI (supervisor)**: el tsconfig solo incluye `src`; el paso typecheck ejecuta ademas `tsc` explicito sobre fake+spec con los flags del tsconfig, y el spec (@domain) entra en el paso domain.
- **Evidencia**: 13 passed dos veces (sin navegador); 11 passed en specs reales; prettier/eslint limpios. NOT_RUN: ninguno.
- **Merge**: PR #217 squash `0435a2e` en `origin/main`; CI 12/12 pass.
