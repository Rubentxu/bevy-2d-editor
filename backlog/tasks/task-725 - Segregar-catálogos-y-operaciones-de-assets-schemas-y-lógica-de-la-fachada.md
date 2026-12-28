---
id: TASK-725
title: Segregar catálogos y operaciones de assets, schemas y lógica de la fachada
status: To Do
assignee: []
created_date: '2026-12-28T21:45:52Z'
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
- [ ] #1 Extracciones por familia en commits focales, root wiring/reexports; mantener comandos y roles existentes.
- [ ] #2 Catálogos, schema, graph/asset CRUD y undo/redo pasan pruebas de contrato y revisiones.
- [ ] #3 Ningún export se pierde; conservar descubrimiento y consumo en frontend/SDK.
<!-- AC:END -->
