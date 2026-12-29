---
id: TASK-26
title: Crear primer slice frontend scene por capacidad sin reescribir App
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:58Z'
labels:
  - area:rust
  - clase:feature
  - oleada:roadmap-v1
milestone: m-6
dependencies:
  - TASK-16
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H6.02
type: feature
ordinal: 26000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
La escena es independiente del bag global de handlers en un caso de uso.

## Evidencia real requerida
React render test + Playwright scene→save→reopen.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- frontend/src/hooks/useSceneHandlers.ts#SceneHandlersContext

Clave de migración: H6.02 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Un flujo scene edit se mueve a features/scene con SceneController/SceneApi. *(Verificado: flujo rename de escena en `frontend/src/features/scene/scene-feature.ts` — createSceneFeature con seam tipada inyectada; una sola cadena de produccion AppShell->CenterDock->SceneTabs; sin window/bridge-call (fitness TASK-19).)*
- [x] #2 AppShell recibe una interfaz pequeña para esa feature; no se instala nuevo gestor de estado. *(Verificado: prop pequena `sceneFeature` a AppShell/CenterDock + campo opcional en SceneHandlersContext; sin libreria de estado nueva; el resto del bag intacto.)*
- [x] #3 Caracterización existente y E2E scene continúan verdes. *(Verificado: equivalencia feature-vs-oraculo legacy 5 escenarios (orden, rechazo tipado con refresh omitido, rechazos genericos/de refresh, sin trim); E2E @persistence 2 passed pre y post; multi-scene 4, smoke 4, task17-fake 13 verdes; build:check PASS.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-26)**: primer slice por capacidad = rename de escena (una cadena de produccion, handler de 5 lineas/2 deps). Caracterizacion primero: no existia E2E de esta ruta de UI; el spec nuevo corrio verde contra el codigo sin modificar antes del movimiento.
- **Residual**: todo lo demas sigue en el bag global (new/delete/tab/save-and-switch, entity edits, assets, dock, AI, viewport); handleRenameScene queda como shim delegante.
- **Cableado CI (supervisor)**: spec @domain al paso domain; el @persistence queda en su cohorte.
- **Merge**: PR #228 squash `38e7503` en `origin/main`; CI 12/12 pass.
