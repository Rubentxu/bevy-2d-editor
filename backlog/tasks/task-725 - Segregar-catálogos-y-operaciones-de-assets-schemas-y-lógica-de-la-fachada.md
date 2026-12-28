---
id: TASK-725
title: Segregar catálogos y operaciones de assets, schemas y lógica de la fachada
status: Done
assignee: []
created_date: '2026-12-28T21:45:52Z'
updated_date: '2026-12-28T22:42:04Z'
labels:
  - r26
  - r26-b31
  - rust-facade
dependencies:
  - TASK-698
  - TASK-712
priority: medium
ordinal: 725000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b31 · P1 · fuentes: R26-08
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Separar adaptador de catálogo/autoría, reusar los servicios existentes; no desplazar toda la complejidad.

Propietario funcional: rust-facade. Alcance candidato: crates/editor-bevy/src/lib.rs, crates/editor-bevy/src/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-282, TASK-339, TASK-427.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/lib.rs#L2376
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/lib.rs#L3209
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/lib.rs#L3667

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Rust unit/integration por familia y WASM export inventory/handshake.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Extracciones por familia en commits focales, root wiring/reexports; mantener comandos y roles existentes.
- [x] #2 Catálogos, schema, graph/asset CRUD y undo/redo pasan pruebas de contrato y revisiones.
- [x] #3 Ningún export se pierde; conservar descubrimiento y consumo en frontend/SDK.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; integrada en main como 2d102a7 (commit del worker a3ef251 en worktree aislado sobre cff0fec, integrado por supervisor vía índice temporal: merge-tree limpio y árbol resultante f639819 reproducido). lib.rs 6406->5342 con wrappers finos, nuevos módulos schema/asset_state/logic_state con cores tipados; exports wasm_bindgen 110=110. Evidencia: task725 test 2 passed, familias afectadas todas ok, cargo check --all-targets y wasm32 --lib Finished. INCIDENTE previo que afecta a esta cadena: el commit de cierre de TASK-712 (ceedd41) barrió por el índice compartido un lib.rs ajeno que revirtió la delegación fina de b22c570 (la fachada volvió a inline; scene_session conserva los cores). No se reescribe historial publicado: b32 (TASK-731) debe reconciliar la fachada con scene_session en su alcance. NOT_RUN: runtime OPFS wasm32 y gates.
<!-- SECTION:FINAL_SUMMARY:END -->
