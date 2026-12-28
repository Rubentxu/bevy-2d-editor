---
id: TASK-712
title: Extraer lifecycle de proyecto y escena de la fachada editor-bevy
status: Done
assignee: []
created_date: '2026-12-28T21:43:29Z'
updated_date: '2026-12-28T22:29:16Z'
labels:
  - r26
  - r26-b30
  - rust-facade
dependencies:
  - TASK-698
priority: medium
ordinal: 712000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b30 · P1 · fuentes: R26-08
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Root mezcla JS IO, escena y persistencia. Reusar ProjectStore y puertos de sesión.

Propietario funcional: rust-facade. Alcance candidato: crates/editor-bevy/src/lib.rs, crates/editor-bevy/src/scene_session.rs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-282, TASK-339, TASK-682.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/lib.rs#L1586
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/lib.rs#L2605

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Tests scene session/copy/custody y smoke guardar/reabrir, native/WASM.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Mover workflows proyecto/scene lifecycle a dueño existente; root sigue reexportando firmas.
- [x] #2 Persistencia, carga, guardado, revisión y cambio de escena conservan contrato y errores.
- [x] #3 Inventario exports y golden output antes/después; no crear store paralelo.
- [x] #4 Dispatch y custody permanecen en el kernel y servicio propietario existente; la fachada delega sin cambiar autoridad ni serialización.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; integrada en main como b22c570 (commit del worker 515343e en worktree aislado, integrado por supervisor vía índice temporal sin tocar el WIP ajeno de lib.rs, que sigue sin commitear en el árbol: renames de otra sesión). Fachada lib.rs delega en scene_session con mismas firmas wasm_bindgen (110=110, inventario golden idéntico). Evidencia en worktree limpio: task712_scene_lifecycle 1 passed; vecinas 62 passed; rebuild/asset 19 passed; cargo check nativo y wasm32 PASS. NOT_RUN: runtime WASM/E2E y gates PipelineK. Ojo cadena: lib.rs del árbol compartido va por detrás de HEAD hasta que aterricen los renames; b31/b32 deben trabajar sobre HEAD (worktree aislado recomendado).
<!-- SECTION:FINAL_SUMMARY:END -->
