---
id: TASK-782
title: Abrir la definición de un recurso desde una instancia y regresar
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:02Z'
updated_date: '2026-12-29T15:54:51Z'
labels:
  - estudios-2d
  - recursos
  - agent-first
dependencies: []
references:
  - frontend/src/components/ProjectAssetBrowser.tsx
  - frontend/src/components/AssetAuthoringView.tsx
  - frontend/src/components/AssetNavigator.tsx
  - frontend/src/components/HierarchyPanel.tsx
priority: high
ordinal: 782000
workflow_history:
  - at: '2026-12-29T10:46:03Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El explorador de archivos, biblioteca, definición de prefab e instancia responden a acciones distintas.

Reutilizar TASK-697, TASK-729, TASK-737. Punto de entrada en frontend/src/components/ProjectAssetBrowser.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Desde Escena localizar por búsqueda o arrastre un recurso, colocar dos instancias y abrir su definición en ventana propia. La cabecera distingue rol, definición y override.
- [ ] #2 Con asset.open, instance.place y lectura de componentes contrastar identidad y referencias tras reabrir. Una edición local y su reversión no cambian la segunda instancia.
- [ ] #3 Recurso ausente o rol incompatible mantiene la escena y explica la acción permitida. Ofrecer la misma colocación por teclado.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T13:16:08Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 2; worktree aislado /var/tmp/mcode-782; no duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 322ab5642582 tree 34be3e0c8b5c; closed via scripts/backlog-close.mjs 2026-12-29. Integrada en origin/main: rebase sobre 54dac70, HEAD 322ab564258250aed99c8ca0972e1a00acb12dbb tree 34be3e0c8b5c7d139c5a5693d052215859c53d69fa802ad02f780b63cb5cd858. Verificado en esta ronda sobre el árbol rebasado: inventory() specs 291/291 rust 247 configs 95, budget --check PASS, orphans PASS, inventory.test.mjs 126/126, cargo focal editor-model scene_asset 37 + editor-bevy 8 + authoring_cli 7, tsc --noEmit 0, Playwright playwright.task782.config.ts 3/3 (AC1/AC2/AC3). Gates: bld rust pipelinek run pipelines/ci/quick.pipeline.kts SUCCESS y pipelines/gates/contracts.pipeline.kts SUCCESS, recibos quick.json+contracts.json validos para HEAD+tree; lane opensandbox-provider-tests NOT_RUN 0/16 (TASK189_TEST_OPENSANDBOX_URL no fijada). Push ff 54dac70..322ab56.
<!-- SECTION:FINAL_SUMMARY:END -->
