---
id: TASK-715
title: Eliminar falsos éxitos y código Rust inactivo acreditado
status: To Do
assignee: []
created_date: '2026-12-28T21:44:02Z'
labels:
  - r26
  - r26-b42
  - rust-quality
dependencies:
  - TASK-698
  - TASK-705
priority: medium
ordinal: 715000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b42 · P1 · fuentes: R26-20, PILOTO-DEAD, R26-23
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Native save graph retorna Ok sin persistir; asset_ref_of/BevyBsnExporter/headwear attachment y allow(dead_code) son candidatos. LocalId alias compatible ya migrado.

Propietario funcional: rust-quality. Alcance candidato: crates/editor-bevy/src/logic_graph.rs, crates/editor-bevy/src/processor.rs, crates/editor-bevy/src/bsn_export.rs, crates/editor-model/src/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-687, TASK-688, TASK-690, TASK-691.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/logic_graph.rs#L42
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/processor.rs#L161
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/bsn_export.rs#L99

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Cargo check/clippy native/WASM aplicables, tests logic graph y consumidor público; corpus.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Native shim devuelve Unsupported typed o se retira tras consumidor auditado; prueba de no falso éxito.
- [ ] #2 Inventariar features, macros, tests, exports y consumidores externos antes de eliminar candidatos; justificar conservados.
- [ ] #3 Mantener LocalId/LayerId compatibilidad TASK-687 y tipos TASK-691; delegaciones operation_log solo se extraen si semántica equivalente/inconsistencia demostrada.
- [ ] #4 Mover únicamente los roundtrips puros duplicados de logic_graph al modelo propietario; conservar un contrato del shim y mantener pruebas de integración que sí acreditan el adaptador.
<!-- AC:END -->
