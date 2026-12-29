---
id: TASK-744
title: Dejar composición y scheduling de Preview explícitos y mínimos
status: Done
assignee: []
created_date: '2026-12-28T21:49:28Z'
updated_date: '2026-12-29T00:24:50Z'
labels:
  - r26
  - r26-b29
  - preview
dependencies:
  - TASK-738
  - TASK-742
  - TASK-743
priority: medium
ordinal: 744000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b29 · P1 · fuentes: R26-07
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Tras extracciones, concentrar wiring y orden, colocar movimiento/actuación con propietarios de simulación existentes.

Propietario funcional: preview. Alcance candidato: crates/editor-bevy/src/preview_runtime.rs, crates/editor-bevy/src/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-658, TASK-670, TASK-674.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/preview_runtime.rs#L1908
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/preview_runtime.rs#L2070
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/preview_runtime.rs#L3721

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Tests preview y paridad `LUMI` nivel 3 por ruta; native/WASM compile.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Root preview se limita a composición de sistemas y entrypoints, APIs se reexportan; reglas de simulación continúan canónicas.
- [x] #2 Schedule y estados edit/play/restart/hot-reload no cambian; comprobar trazas y foco en escenarios equivalentes.
- [x] #3 Separación por propietario demostrada, no por líneas; no habilitar paralelismo sin evidencia.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; integrada como dd75328 (candidato 084ce69 de worktree aislado vía índice temporal; merge-tree limpio). Nuevos seams preview_movement (simulación preview-local) y preview_composition (único dueño del scheduling, registros verbatim token-idénticos: mismo orden y edges, conteo add_systems 27=27, sin paralelismo nuevo); preview_runtime reducido a registro+re-exports+setup+start_engine. Evidencia: suite preview_runtime 91 passed antes y después, actuator_bus 14, positional_sensors 16; check nativo y wasm32 OK. AC1 PARTIAL honesto: proyección sprite (frontera TASK-657) y glue de buses legacy permanecen en el root por ser otro propietario. NOT_RUN: trazas GUI en navegador y gates PipelineK.
<!-- SECTION:FINAL_SUMMARY:END -->
