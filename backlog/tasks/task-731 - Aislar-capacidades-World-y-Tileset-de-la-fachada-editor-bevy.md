---
id: TASK-731
title: Aislar capacidades World y Tileset de la fachada editor-bevy
status: Done
assignee: []
created_date: '2026-12-28T21:47:02Z'
updated_date: '2026-12-28T22:57:04Z'
labels:
  - r26
  - r26-b32
  - rust-facade
dependencies:
  - TASK-719
  - TASK-712
  - TASK-725
priority: medium
ordinal: 731000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b32 · P1 · fuentes: R26-08
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
El root también actúa como controlador World y Tileset; extraer casos de uso sin replicar modelo.

Propietario funcional: rust-facade. Alcance candidato: crates/editor-bevy/src/lib.rs, crates/editor-bevy/src/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-564, TASK-682.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/lib.rs#L4327
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/lib.rs#L4859

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- cargo test -p editor-bevy --test world_studio_command; WASM/CLI afectados.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 API pública y autoridad World/TileSet conservadas; fachada delega, no orquesta reglas de dominio.
- [x] #2 Crear/editar/conectar/cargar y pintar/reabrir terrain representable sin regresión, incluidos rechazos de B03-B05.
- [x] #3 Inventario y paridad por rutas existentes, sin otro servicio universal.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; integrada en main como 8da2ddc (commit del worker 4360827 en worktree aislado, integrado por supervisor vía índice temporal; árbol resultante 8652218 idéntico al merge-tree verificado). Reconciliada la fachada con los cores de scene_session (recuperada la delegación de TASK-712 perdida en ceedd41, errores tipados TASK-709 preservados) y segregados World/Tileset en world_state.rs/tileset.rs con wrappers finos; conteo wasm_bindgen 110 idéntico. Evidencia: check nativo+wasm32 Finished, task731/task712/task725 ok, --lib 600 passed/1 ignored, re-verificado sobre el árbol fusionado. Convergencia deliberada declarada: validate_world_topology_wasm pasa de panic a error con el mismo texto. NOT_RUN: runtime OPFS en navegador. El lib.rs del árbol compartido sigue con WIP ajeno sin commitear (no tocado).
<!-- SECTION:FINAL_SUMMARY:END -->
