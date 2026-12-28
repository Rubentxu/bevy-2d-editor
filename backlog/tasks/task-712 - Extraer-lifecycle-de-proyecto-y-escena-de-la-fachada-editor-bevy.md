---
id: TASK-712
title: Extraer lifecycle de proyecto y escena de la fachada editor-bevy
status: To Do
assignee: []
created_date: '2026-12-28T21:43:29Z'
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
- [ ] #1 Mover workflows proyecto/scene lifecycle a dueño existente; root sigue reexportando firmas.
- [ ] #2 Persistencia, carga, guardado, revisión y cambio de escena conservan contrato y errores.
- [ ] #3 Inventario exports y golden output antes/después; no crear store paralelo.
- [ ] #4 Dispatch y custody permanecen en el kernel y servicio propietario existente; la fachada delega sin cambiar autoridad ni serialización.
<!-- AC:END -->
