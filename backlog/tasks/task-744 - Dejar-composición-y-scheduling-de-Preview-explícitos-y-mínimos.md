---
id: TASK-744
title: Dejar composición y scheduling de Preview explícitos y mínimos
status: To Do
assignee: []
created_date: '2026-12-28T21:49:28Z'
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
- [ ] #1 Root preview se limita a composición de sistemas y entrypoints, APIs se reexportan; reglas de simulación continúan canónicas.
- [ ] #2 Schedule y estados edit/play/restart/hot-reload no cambian; comprobar trazas y foco en escenarios equivalentes.
- [ ] #3 Separación por propietario demostrada, no por líneas; no habilitar paralelismo sin evidencia.
<!-- AC:END -->
