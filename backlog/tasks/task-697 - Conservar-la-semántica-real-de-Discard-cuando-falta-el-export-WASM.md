---
id: TASK-697
title: Conservar la semántica real de Discard cuando falta el export WASM
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-28T21:40:35Z'
updated_date: '2026-12-29T00:15:07Z'
labels:
  - r26
  - r26-b06
  - frontend
dependencies: []
priority: high
ordinal: 697000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b06 · P0 · fuentes: R26-01
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
El fallback scene_switch_commit no equivale a discard y puede confirmar el efecto equivocado.

Propietario funcional: frontend. Alcance candidato: frontend/src/engine-bridge.ts, frontend/src/services/scenes.ts, frontend/src/hooks/useSceneHandlers.ts. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-138, TASK-444, TASK-538.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/engine-bridge.ts#L1594
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/services/scenes.ts#L66
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/lib.rs#L2665
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/hooks/useSceneHandlers.ts#L2504

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Proof de bridge y servicios scenes existente, con fixture ausencia de export.
- Playwright focal de guardado y descarte (seleccionar specs TASK-138/444 existentes).

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Sin binding de discard, error/capability no disponible tipado sin invocar commit ni perder borrador o diálogo.
- [x] #2 Con binding real, descartar y reabrir demuestra que la edición no persiste; Save y Cancel conservan semántica.
- [x] #3 Fixture de puente degradado y recorrido real; registrar NOT_RUN cuando el navegador no esté disponible.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre TASK-697 (R26 b06). Implementación en main: 11a0ed4 (engine-bridge registra discard solo si el módulo exporta scene_discard_and_switch/discard_scene_changes, sin fallback a scene_switch_commit; scenes.ts lanza DiscardExportUnavailableError code=export_not_available antes de mutar; useSceneHandlers failDiscard re-arma intent y conserva diálogo/borrador). Ajuste de specs en 2040334 (test(frontend): align TASK-138/444 journeys with TASK-573 create-activation guard): al crear escena desde diálogo con escena actual sucia, TASK-573 activa la pestaña y abre el guard; se elimina el segundo clic interceptado por el overlay y se conserva el contrato original (Cancel mantiene escena/estado; Discard revierte). Verificación independiente sobre revisión final 2040334: (1) npx playwright test --config playwright.task697.config.ts tests/task138-unsaved-guard.spec.ts tests/task444-scene-navigation.spec.ts -> 2 passed (1.8m), EXIT=0, Chromium headless + vite :53197 + WASM real frontend/src/wasm/editor_application_bg.wasm con ambos exports; (2) node tools/pipeline-inventory/node-proofs.mjs --profile quick -> EXIT=0 con SCENES-DISCARD NODE PROOF: PASS (23 assertions); (3) prettier/eslint del diff: líneas añadidas conformes; el drift prettier en task138 ~L199 y errores eslint en L337/346 son preexistentes (verificado que HEAD ya falla prettier). Evidencia por AC: AC1 PASS proof degradado (solo scene_switch_commit -> detectDiscardCapability missing ambos, createDiscardBridgeBindings no registra discard, commit.calls=[] en discard, error tipado; handler conserva borrador/diálogo) — límite: fixture degradado es proof headless con fakes in-memory, no existe build WASM degradado real para UI; AC2 PASS journey real WASM/navegador: TASK-138 dirty->Save->editar->crear B->guard->Discard B->volver A muestra baseline guardado (Entity 1 ausente, indicadores limpios), guard-Save conserva nombre; TASK-444 aislamiento dirty por escena, switch-guard Cancel conserva escena+cambios, delete-guard Cancel, Discard B->A, política LAST_SCENE; AC3 PASS fixture degradado + journey real RUN (no NOT_RUN). Screenshots: /tmp/task697-ux-138/ (7 PNG); logs /tmp/mcode-697-e2e-main.log, /tmp/mcode-697-quick.log. Límites: playwright.task697.config.ts mantiene forma legacy equivalente al factory TASK-726 (migración separada); pantallas evidencia en /tmp (efímeras).
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-28T23:56:55Z

---

Reserva mcode-goal (sesión MiniMax Code): la implementación 11a0ed4 ya está en main; esta reserva cubre el rerun pendiente del journey Playwright TASK-138/444 (AC2/AC3) en worktree aislado /tmp/mcode-697. No duplicar; coordinar con la sesión muse.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Discard sin export WASM lanza error tipado sin invocar commit ni perder borrador/diálogo (proof 23 aserciones); journey real Playwright TASK-138/444 con WASM real verificado en revisión 2040334 (2 passed, 1.8m) y specs alineadas al guard TASK-573.
<!-- SECTION:FINAL_SUMMARY:END -->
