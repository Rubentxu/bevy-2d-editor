---
id: TASK-775
title: Comparar el material de un sprite en la escena y el Player
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:00Z'
updated_date: '2026-12-31T01:13:27Z'
labels:
  - estudios-2d
  - materiales
  - agent-first
dependencies: []
references:
  - crates/editor-bevy/src/sprite_materials.rs
  - frontend/src/components/InspectorPanel.tsx
priority: medium
ordinal: 775000
workflow_history:
  - at: '2026-12-29T10:46:00Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Un recurso generado puede perder su efecto al salir de la vista previa.

Reutilizar TASK-58, TASK-68, TASK-584. Punto de entrada en crates/editor-bevy/src/sprite_materials.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Desde el inspector abrir la comparación de destello y disolución en el mismo fotograma y recuperar la selección al cerrar.
- [ ] #2 Fijar parámetros y tiempo por la ruta de componentes Rust y por GUI. Comparar recurso y parámetros serializados con los del Player.
- [ ] #3 Acreditar el resultado visual de un preset en dos tiempos. Una textura ausente señala el recurso y el destino afectado. No ofrecer un editor arbitrario de shaders.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD f64978993f07 tree 4dfd04213d00; closed via scripts/backlog-close.mjs 2026-12-31. Integrated rebased onto origin/main 9ad3b28 (HEAD f64978993f07 tree 4dfd04213d00): focal task775 spec 1 passed on final tree, player_presentation 16 passed+1 ignored, play-window presentation_fixup 1 passed, editor-bevy lib sprite 44 passed, editor-model sprite 16 passed; inventory measured full-union 221 specs 312/312 configs 119/103-unref budget PASS; quick gate SUCCESS + contracts gate SUCCESS receipts valid for HEAD+tree; opensandbox-provider-tests NOT_RUN 0/16 (TASK189_TEST_OPENSANDBOX_URL unset), not counted PASS
<!-- SECTION:FINAL_SUMMARY:END -->
