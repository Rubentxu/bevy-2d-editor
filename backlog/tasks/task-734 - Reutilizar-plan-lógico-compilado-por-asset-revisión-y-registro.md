---
id: TASK-734
title: Reutilizar plan lógico compilado por asset, revisión y registro
status: Done
assignee: []
created_date: '2026-12-28T21:47:36Z'
updated_date: '2026-12-28T23:05:11Z'
labels:
  - r26
  - r26-b25
  - runtime
dependencies:
  - TASK-724
  - TASK-730
priority: medium
ordinal: 734000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b25 · P1 · fuentes: R26-26
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
La topología Kahn ya existe (663/690); se revalida/planifica y escanea aristas por nodo durante evaluación.

Propietario funcional: runtime. Alcance candidato: crates/editor-bevy/src/logic_evaluator.rs, crates/editor-model/src/graph_kernel.rs, crates/editor-model/src/graph_kernel/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-663, TASK-690.
No objetivos: No reescribir Kahn ni crear otro evaluador.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/logic_evaluator.rs#L173
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/logic_evaluator.rs#L553
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/logic_evaluator.rs#L713

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Unitarios graph_kernel/logic_evaluator; differential runtime y benchmark reproducible.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Plan y adyacencias/slots tipados reutilizables con clave asset/revisión/generación del registry; invalidar edición y registro.
- [x] #2 Conservar determinismo, precedencia diagnóstica, entradas ausentes y trazas; paridad con evaluador anterior en fixtures.
- [x] #3 Benchmark 100 actores con grafo común: coste tick, alloc y p95 antes/después; si caching no mejora o rompe invariantes, conservar opción más simple con evidencia.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; integrada como 2340d56 (commit del worker 703d19a en worktree aislado, vía índice temporal; árbol 29174e1). Plan compilado reutilizable (Kahn vía graph_kernel + slots tipados) con caché por (asset,versión,generación del registry); precedencia diagnóstica y semántica de slots preservadas. Evidencia: bench 100 actores 200 ticks debug mean 14202->5089 us (-64%), allocs/tick 24700->13200 (-47%), checksum idéntico; logic_evaluator 73 passed; integración focal verde. Límite: el clon del asset por evaluación permanece (siguiente coste). NOT_RUN: gates PipelineK.
<!-- SECTION:FINAL_SUMMARY:END -->
