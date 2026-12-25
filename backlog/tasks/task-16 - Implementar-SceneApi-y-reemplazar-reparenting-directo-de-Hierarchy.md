---
id: TASK-16
title: Implementar SceneApi y reemplazar reparenting directo de Hierarchy
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:58Z'
labels:
  - area:rust
  - clase:feature
  - oleada:roadmap-v1
milestone: m-3
dependencies:
  - TASK-15
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H3.02
type: feature
ordinal: 16000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
React envía intención sin conocer dispatch_command ni JSON de CommandEnvelope.

## Evidencia real requerida
Playwright arrastrar a padre, a raíz y ciclo inválido; undo/redo y snapshot del árbol.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- frontend/src/components/HierarchyPanel.tsx#reparent

Clave de migración: H3.02 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Hierarchy recibe onReparent(id; parent) y el caso real pasa por SceneApi. *(Verificado: prop `onReparent` cableada en `useAppModeController` hacia `handleReparent`/`createSceneApi` en `frontend/src/services/scene-api.ts`; drags reales a padre y a raiz verdes en Playwright.)*
- [x] #2 Errores de ciclo / ID inexistente aparecen en UI de forma accionable. *(Verificado: el rechazo por ciclo muestra toast `Reparent failed: ...` (test de navegador con arbol sin cambio; antes el throw escapaba sin captura y no se veia nada). El ID inexistente no es producible por drag y queda cubierto a nivel SceneApi por el mismo camino `result.error` -> toast.)*
- [x] #3 No hay import bridge-call ni window as any en HierarchyPanel. *(Verificado: guarda de fuente en el spec nuevo; el fichero ya no contiene bridge-call, dispatch_command, ReparentEntity ni acceso `window` alguno.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-16)**: nuevo servicio `frontend/src/services/scene-api.ts` con `reparent(entityId, newParentId | null)` por intencion y builder puro `buildReparentEnvelope(...)` (sin imports de runtime, testeable en Node). Archivo nuevo en vez de extender `scenes.ts`: scenes.ts posee el ciclo de vida del registro de escenas; SceneApi posee comandos de documento via gateway. El sobre es byte-equivalente al legado (misma forma, misma metadata authorship/timestamp; Rust deriva el padre real e ignora old_parent).
- **Errores**: antes el throw de Rust (`WouldCreateCycle`/`EntityNotFound`) escapaba del handler de drop sin captura — silencio total. Ahora `handleReparent` muestra el canal de toasts existente, igual que los handlers hermanos. Sin cambio Rust.
- **Evidencia**: RED 6 failed/2 passed -> GREEN 8 passed en `frontend/tests/task16-sceneapi-reparent.spec.ts` (guardas, sobre exacto, drag padre/raiz/ciclo con toast, undo); regresion `entity-drag-drop` 3 passed; `tsc --noEmit` exit 0; `build:check` PASS; eslint/prettier limpios. Spec (@domain) anadido al paso domain de CI por integracion del supervisor.
- **Riesgo residual**: el handler de drag queda fire-and-forget async como los hermanos (snapshot actualiza al instante; poll de 500 ms de respaldo). Preexistente fuera de alcance: import sin uso de HierarchyPanel en App.tsx.
- **Merge**: PR #216 squash `ab2999d` en `origin/main`; CI 12/12 pass.
