---
id: TASK-757
title: Abrir desde Mundo el nivel exacto y volver al mismo nodo
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:54Z'
updated_date: '2026-12-29T13:52:04Z'
labels:
  - estudios-2d
  - navegación
  - agent-first
dependencies: []
references:
  - frontend/src/components/AppShell.tsx
  - frontend/src/components/WorldWorkspace.tsx
  - frontend/src/components/AssetAuthoringView.tsx
priority: high
ordinal: 757000
workflow_history:
  - at: '2026-12-29T10:45:55Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El doble clic en bosque-b descarta la referencia en AppShell. La prueba del prototipo vuelve a Escena.

Reutilizar TASK-83, TASK-160, TASK-450. Punto de entrada en frontend/src/components/AppShell.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Con dos niveles del mismo nombre visible se abre por identidad el elegido y Volver recupera nodo y encuadre.
- [x] #2 asset.open y la GUI resuelven el mismo documento y revisión. Una referencia perdida explica el fallo y mantiene Mundo.
- [x] #3 Playwright reproduce el fallo y verifica nombre, identidad y rol tras recargar. Cancelar con cambios sucios conserva el origen.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre TASK-757 (goal tg_lm5nlsvtramy8ngr3b). Integrada en main bbec780 (feat(world): open exact level from World and return to same node (TASK-757)); commit worker b343074. Causa: el doble clic en Mundo descartaba la referencia del nivel elegido al cruzar AppShell y Volver siempre caía a Escena; se conserva identidad (asset_id), nodo y encuadre del workspace Mundo en la ruta compartida, se propaga la referencia al abrir y se muestra diagnóstico de referencia perdida sin salir de Mundo; asset.open usa el mismo documento/revisión que la GUI (open_level_from_world_wasm/open_scene_asset/get_scene_asset_catalog_json existentes), sin cambios Rust. Ficheros: App.tsx, AppShell.tsx, AssetAuthoringView.tsx, WorldWorkspace.tsx, hooks useAppModeController/useEditorWorkspaceController/useSceneHandlers/useWorldWorkspace, spec task757-world-open-level.spec.ts en full w800, config focal playwright.task757.config.ts, pins/baseline (specs 289/289, rust 247, configs 93, unref 77, union full 198). Evidencia AC1-AC3 (árbol fusionado final c7685ee): Playwright focal puerto 53757 -> 2 passed (17.4s) cubriendo dos niveles homónimos bosque-b/bosque-b-2 abiertos por identidad, zoom/pan 121% preservados al volver, paridad asset-open CLI vs GUI vs OPFS (asset_id/rol/version/revision SHA-256), referencia borrada mantiene Mundo con error explicado, edición sucia + Back/Cancel conserva origen y Discard/reload persiste identidad/rol/nivel; inventory.test.mjs -> 126/126 (59s); budget.mjs --check PASS; orphans/inventory PASS; worker: focal 2 passed (18.9s), inventory.test 126/126, tsc/eslint/prettier segun spec. Límites: NOT_RUN PipelineK T4/T5 y push remoto (hecho por supervisora); mensajes/atributos data-* añadidos son aditivos; la spec no administra topology issues del diagnóstico de Mundo (ajeno a AC).
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T13:03:00Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): navegacion Mundo, tras TASK-758; worktree aislado /var/tmp/mcode-757; no duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Abrir desde Mundo el nivel exacto por identidad conservando nodo/encuadre y volver con el mismo origen; paridad asset.open/GUI y diagnóstico de referencia perdida; integrada bbec780, focal Playwright 2/2 e inventory.test 126/126.
<!-- SECTION:FINAL_SUMMARY:END -->
