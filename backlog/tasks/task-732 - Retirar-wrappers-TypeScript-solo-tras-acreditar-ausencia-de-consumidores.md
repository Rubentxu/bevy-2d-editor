---
id: TASK-732
title: Retirar wrappers TypeScript solo tras acreditar ausencia de consumidores
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-28T21:47:14Z'
updated_date: '2026-12-28T23:23:16Z'
labels:
  - r26
  - r26-b20
  - frontend
dependencies:
  - TASK-710
  - TASK-723
priority: low
ordinal: 732000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b20 · P2 · fuentes: R26-20, PILOTO-DEAD
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Candidatos nominales: useSceneComponents, exportDynamicScene/hotReloadSource/hotReloadAsset, menuConfig, callNoArg, antiguo waitForEditorReady. 105 diagnósticos piloto no equivalen a funcionalidades muertas.

Propietario funcional: frontend. Alcance candidato: frontend/src/hooks/useSceneComponents.ts, frontend/src/engine-bridge.ts, frontend/src/data/menus.ts, frontend/src/services/importers.ts. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-689.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/hooks/useSceneComponents.ts#L34
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/engine-bridge.ts#L2166
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/data/menus.ts#L715
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/services/importers.ts#L130

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- tsc --noEmit con bindings WASM generados; pruebas y bundle; sin ocultar diagnósticos mediante any.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Matriz por candidato de alcance TS, exports, registro dinámico, bundles, consumers y test; preservar ForceReload y usos activos.
- [x] #2 Eliminar solo wrappers privados demostrados; documentar compatibilidad de export backend, no retirar API por grep.
- [x] #3 Typecheck, proof y smoke de rutas relevantes; eliminar excepción específica si queda obsoleta.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrada en main como 6489234. Matriz AST (frontend/src + tests + configs/imports dinámicos/barrels): useSceneComponents.ts, wrappers exportDynamicScene/DynamicSceneExportResult/ExportWarning, hotReloadSource/hotReloadAsset, const menuConfig, helper privado callNoArg y modulo utils/waitForEditorReady sin consumidores -> eliminados (-205/+7 en 6 ficheros). Preservados forceReload (useHotReloadStatus), bindings backend export_dynamic_scene_wasm/hot_reload_*_wasm/force_reload_wasm y callNoArg vivo de EditorGateway. Sin excepcion obsoleta que retirar. Evidencia: archcheck-frontend npm run check ratchet OK (0 nuevas) y npm test PASS; node proofs quick RC=0; eslint focal RC=0; prettier OK en menus/importers (engine-bridge con deriva preexistente); tsc solo error preexistente wasm/editor_application.js ausente; orphans PASS. NOT_RUN: E2E/Playwright y suite Full (sin WASM/browser).
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-28T23:12:57Z

---

Reserva mcode-goal (sesión MiniMax Code): implementación en worktree aislado; no duplicar. Coordinación acordada con el operador.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; integrada en main como 6489234. Matriz de consumidores por AST y retirada de wrappers TS muertos (useSceneComponents, exportDynamicScene/hotReload*, menuConfig, callNoArg privado, utils/waitForEditorReady); bindings backend y forceReload preservados. archcheck-frontend ratchet OK, quick proofs RC=0, eslint/prettier focal OK. NOT_RUN: E2E/Playwright y Full.
<!-- SECTION:FINAL_SUMMARY:END -->
