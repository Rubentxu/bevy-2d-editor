---
id: TASK-19
title: Restringir window.* al test adapter y eliminar bindings productivos sobrantes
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
  - TASK-18
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H3.05
type: task
ordinal: 19000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Ningún componente de producción accede a globals por nombre para mutar editor.

## Evidencia real requerida
Comparar test dev vs build production, ejecutar lint, typecheck y Playwright smoke.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- frontend/src/engine-bridge.ts#initEngine

Clave de migración: H3.05 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La entrada de test tiene namespace explícito y no expone operaciones privilegiadas en build producción. *(Verificado: las 8 operaciones solo-test viven en `window.__editorTest__` registrado solo con `import.meta.env.DEV` (helper `editorTestNamespace()` en engine-bridge.ts); `simulate-init-failure` tambien gateado por DEV; grep en dist/: 0 ocurrencias de `__editorTest__`/`allowEngineInit`/`simulate-init-failure`. La readiness `__bevyEngineStarted` y los externs `opfs_*`/`onFrameEnd` de Rust quedan top-level por ser contrato de produccion.)*
- [x] #2 Fitness del frontend detecta imports directos de bridge-call en components/features y window mutante. *(Verificado: `frontend/tests/window-surface-fitness.spec.ts` 3 passed, ratchet con allowlists exactos — 6 componentes con bridge-call y escrituras window en App.tsx/useEditorWorkspaceController/validation-center; falsacion en ambas vias -> RED exit 1, revertido.)*
- [x] #3 Compilación y smoke con Playwright conservan readiness y operaciones de test. *(Verificado: consumidores del namespace en dev — double-init 1, engine-init-recovery 3, plugin-permission 5, editor-ready+smoke 10, characterization 1, engine 2, git-friendly 1; build:check PASS; readiness intacta.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-19)**: slice ratchet, sin migrar componentes. Inventario: 141 asignaciones window.* (140 nombres) en engine-bridge; 8 solo-test migradas a `window.__editorTest__` (DEV-only). Bindings sobrantes: los 3 candidatos sin llamadas TS tienen consumidor Rust (`js_namespace = window`); eliminados: ninguno, sin prueba de cero llamadas no se borra nada.
- **Fitness**: allowlists con conteos de hoy y coincidencia exacta obligada — crecer o dejar obsoleta una entrada falla. Residual para encoger: migrar los 6 componentes (AddComponentButton, ProjectAssetBrowser, RuntimePreviewInspector, SchemaAuthoringPanel, SearchTab, StatusBar) a services; mover bindTestHooks/App.tsx al namespace DEV; retirar instalaciones de validation-center.
- **Incidente declarado**: un `prettier --write` con workdir erroneo normalizo formato (sin cambio semantico) en 4 specs ya sucios del checkout principal; no revertido para no destruir WIP ajeno. El diff de la tarea no incluye ese churn.
- **Cableado CI (supervisor)**: spec de fitness al paso domain. Nota: la primera version lo puso tambien en la linea tsc explicita y rompio por imports node:fs sin @types/node en ese contexto; corregido en dos commits de CI dentro del mismo PR.
- **Merge**: PR #219 squash `a3f5b26` en `origin/main`; CI 12/12 pass.
